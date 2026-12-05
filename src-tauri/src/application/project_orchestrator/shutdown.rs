use super::*;

#[derive(Debug, PartialEq, Eq)]
pub struct ServiceStopBlocked {
    pub service_id: ServiceId,
    pub dependent_id: ServiceId,
}

#[derive(Debug, Default)]
pub struct StopReport {
    pub stopped: Vec<ServiceId>,
    pub already_stopped: Vec<ServiceId>,
    pub remaining: Vec<ServiceId>,
    pub failures: Vec<ServiceStopFailure>,
    pub blocked: Vec<ServiceStopBlocked>,
    pub cancelled: bool,
}

impl<A: ServiceAdapter + 'static> ProjectOrchestrator<A> {
    pub async fn stop_all(
        &self,
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<StopReport, OrchestrationError> {
        let selected = self.graph.topological_order().iter().cloned().collect();
        self.stop_services(selected, timeout, cancellation).await
    }

    pub async fn stop_selected(
        &self,
        selected: &[ServiceId],
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<StopReport, OrchestrationError> {
        let mut affected = HashSet::new();
        for id in selected {
            if !self.services.contains_key(id) {
                return Err(OrchestrationError::ServiceNotFound(id.clone()));
            }
            affected.insert(id.clone());
        }
        for id in self.graph.topological_order() {
            if self
                .graph
                .dependencies(id)
                .unwrap_or_default()
                .iter()
                .any(|id| affected.contains(id))
            {
                affected.insert(id.clone());
            }
        }
        self.stop_services(affected, timeout, cancellation).await
    }

    async fn stop_services(
        &self,
        selected: HashSet<ServiceId>,
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<StopReport, OrchestrationError> {
        if timeout.is_zero() || std::time::Instant::now().checked_add(timeout).is_none() {
            return Err(OrchestrationError::InvalidShutdownTimeout);
        }
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(OrchestrationError::Cancelled),
            operation = self.operation.lock() => operation,
        };
        for (_, service) in self
            .services
            .iter()
            .filter(|(id, _)| selected.contains(*id))
        {
            let mut recovery = service.recovery.lock().await;
            recovery.manual_revision = recovery.manual_revision.wrapping_add(1);
            recovery.stop_requested = true;
        }

        let mut report = StopReport::default();
        let mut protected: HashMap<ServiceId, ServiceId> = HashMap::new();
        for service_id in self.graph.topological_order().iter().rev() {
            if !selected.contains(service_id) {
                continue;
            }
            if cancellation.is_cancelled() {
                report.cancelled = true;
                break;
            }
            let Some(service) = self.services.get(service_id) else {
                return Err(OrchestrationError::ServiceNotFound(service_id.clone()));
            };
            if service.lifecycle.state().await == ProcessState::Stopped {
                report.already_stopped.push(service_id.clone());
                let mut recovery = service.recovery.lock().await;
                recovery.status.blocked_by = None;
                recovery.status.last_error = None;
                recovery.status.propagation_errors.clear();
                continue;
            }
            if let Some(dependent_id) = protected.get(service_id) {
                report.blocked.push(ServiceStopBlocked {
                    service_id: service_id.clone(),
                    dependent_id: dependent_id.clone(),
                });
                continue;
            }
            match service.lifecycle.stop(timeout).await {
                Ok(()) => {
                    report.stopped.push(service_id.clone());
                    let mut recovery = service.recovery.lock().await;
                    recovery.status.blocked_by = None;
                    recovery.status.last_error = None;
                    recovery.status.propagation_errors.clear();
                }
                Err(source) => {
                    service.recovery.lock().await.status.last_error = Some(source.clone());
                    report.failures.push(ServiceStopFailure {
                        service_id: service_id.clone(),
                        source,
                    });
                    self.protect_dependencies(service_id, &mut protected);
                }
            }
        }

        for service_id in self.graph.topological_order().iter().rev() {
            if !selected.contains(service_id) {
                continue;
            }
            if let Some(service) = self.services.get(service_id)
                && service.lifecycle.state().await != ProcessState::Stopped
            {
                report.remaining.push(service_id.clone());
            }
        }
        if report.failures.is_empty() && report.remaining.is_empty() && !report.cancelled {
            Ok(report)
        } else {
            Err(OrchestrationError::StopFailed {
                project_id: self.project_id.clone(),
                report: Box::new(report),
            })
        }
    }

    fn protect_dependencies(
        &self,
        dependent_id: &ServiceId,
        protected: &mut HashMap<ServiceId, ServiceId>,
    ) {
        let mut pending: Vec<_> = self
            .graph
            .dependencies(dependent_id)
            .unwrap_or_default()
            .iter()
            .collect();
        while let Some(service_id) = pending.pop() {
            if protected.contains_key(service_id) {
                continue;
            }
            protected.insert(service_id.clone(), dependent_id.clone());
            pending.extend(self.graph.dependencies(service_id).unwrap_or_default());
        }
    }
}
