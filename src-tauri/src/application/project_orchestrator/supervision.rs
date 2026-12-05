use tokio::time::Instant;

use super::*;
use crate::{
    application::service_lifecycle::LifecycleEventKind,
    domain::{AdapterErrorKind, ProcessState},
};

const MAX_RESTART_ATTEMPTS: u8 = 3;
const RESTART_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestartPolicy {
    #[default]
    Manual,
    OnFailure,
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
#[error("Failed to stop service {service_id:?}: {source}")]
pub struct ServiceStopFailure {
    pub service_id: ServiceId,
    #[source]
    pub source: LifecycleError,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecoveryStatus {
    pub policy: RestartPolicy,
    pub restart_attempts: u8,
    pub blocked_by: Option<ServiceId>,
    pub last_error: Option<LifecycleError>,
    pub propagation_errors: Vec<ServiceStopFailure>,
}

#[derive(Default)]
pub(super) struct RecoveryControl {
    pub status: RecoveryStatus,
    pub options: Option<StartOptions>,
    pub manual_revision: u64,
    pub stop_requested: bool,
}

struct PendingRestart {
    due: Instant,
    generation: u64,
    stop_revision: u64,
    manual_revision: u64,
}

pub(super) struct Supervisor<A: ServiceAdapter> {
    graph: Arc<DependencyGraph>,
    services: Arc<HashMap<ServiceId, ManagedService<A>>>,
    operation: Arc<Mutex<()>>,
    notifications: Arc<Notify>,
    shutdown: CancellationToken,
}

impl<A: ServiceAdapter + 'static> Supervisor<A> {
    pub(super) fn new(orchestrator: &ProjectOrchestrator<A>) -> Self {
        Self {
            graph: orchestrator.graph.clone(),
            services: orchestrator.services.clone(),
            operation: orchestrator.operation.clone(),
            notifications: orchestrator.notifications.clone(),
            shutdown: orchestrator.shutdown.clone(),
        }
    }

    pub(super) async fn run(self) {
        let mut handled = HashMap::new();
        let mut pending: HashMap<ServiceId, PendingRestart> = HashMap::new();
        loop {
            let deadline = pending.values().map(|restart| restart.due).min();
            tokio::select! {
                biased;
                _ = self.shutdown.cancelled() => return,
                _ = self.notifications.notified() => {},
                _ = async {
                    if let Some(deadline) = deadline {
                        tokio::time::sleep_until(deadline).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {},
            }
            let _operation = tokio::select! {
                biased;
                _ = self.shutdown.cancelled() => return,
                operation = self.operation.lock() => operation,
            };
            for service_id in self.graph.topological_order() {
                let Some(service) = self.services.get(service_id) else {
                    continue;
                };
                let Some(event) = service.lifecycle.terminal_event().await else {
                    continue;
                };
                if handled.get(service_id) == Some(&event.sequence) {
                    continue;
                }
                handled.insert(service_id.clone(), event.sequence);
                let restartable = match event.kind {
                    LifecycleEventKind::StartupFailed => true,
                    LifecycleEventKind::Exited { success } => !success,
                };
                let (options, revision, blocked, stop_requested) = {
                    let recovery = service.recovery.lock().await;
                    (
                        recovery.options,
                        recovery.manual_revision,
                        recovery.status.blocked_by.is_some(),
                        recovery.stop_requested,
                    )
                };
                let Some(options) = options else {
                    continue;
                };
                let (_, stop_revision) = service.lifecycle.restart_stamp().await;
                if blocked
                    || (stop_requested
                        && service.lifecycle.state().await == ProcessState::Stopped
                        && stop_revision != event.stop_revision)
                {
                    continue;
                }
                let failures = self.propagate(service_id, options.shutdown_timeout).await;
                let (_, stop_revision) = service.lifecycle.restart_stamp().await;
                let mut recovery = service.recovery.lock().await;
                recovery.status.propagation_errors = failures;
                recovery.status.last_error = event.error.map(LifecycleError::Adapter);
                if restartable
                    && !stop_requested
                    && stop_revision == event.stop_revision
                    && recovery.status.policy == RestartPolicy::OnFailure
                    && recovery.status.restart_attempts < MAX_RESTART_ATTEMPTS
                {
                    pending.insert(
                        service_id.clone(),
                        PendingRestart {
                            due: Instant::now() + RESTART_DELAY,
                            generation: event.generation,
                            stop_revision: event.stop_revision,
                            manual_revision: revision,
                        },
                    );
                }
            }

            let now = Instant::now();
            for service_id in self.graph.topological_order() {
                if self.shutdown.is_cancelled() {
                    return;
                }
                if pending
                    .get(service_id)
                    .is_some_and(|restart| restart.due <= now)
                    && let Some(restart) = pending.remove(service_id)
                {
                    self.restart(service_id, restart, &mut pending).await;
                }
            }
        }
    }

    pub(super) async fn propagate(
        &self,
        root: &ServiceId,
        timeout: Duration,
    ) -> Vec<ServiceStopFailure> {
        let mut affected = HashSet::from([root.clone()]);
        for service_id in self.graph.topological_order() {
            if self
                .graph
                .dependencies(service_id)
                .is_some_and(|dependencies| {
                    dependencies
                        .iter()
                        .any(|dependency| affected.contains(dependency))
                })
            {
                affected.insert(service_id.clone());
            }
        }
        let mut failures = Vec::new();
        for service_id in self.graph.topological_order().iter().rev() {
            if service_id == root || !affected.contains(service_id) {
                continue;
            }
            let Some(service) = self.services.get(service_id) else {
                continue;
            };
            let state = service.lifecycle.state().await;
            let last_error = service.lifecycle.last_error().await;
            let dependency = {
                let mut recovery = service.recovery.lock().await;
                if (recovery.stop_requested && state == ProcessState::Stopped)
                    || !service.enabled
                    || (recovery.options.is_none() && state == ProcessState::Stopped)
                {
                    continue;
                }
                if recovery.status.blocked_by.is_some()
                    && state == ProcessState::Failed
                    && last_error
                        .is_some_and(|error| error.kind == AdapterErrorKind::DependencyFailed)
                {
                    continue;
                }
                if recovery.status.blocked_by.is_none() {
                    recovery.manual_revision = recovery.manual_revision.wrapping_add(1);
                    recovery.status.blocked_by = Some(root.clone());
                }
                recovery.status.blocked_by.clone()
            };
            let Some(dependency) = dependency else {
                continue;
            };
            let result = service
                .lifecycle
                .dependency_failed(&dependency, timeout)
                .await;
            service.recovery.lock().await.status.last_error = result.as_ref().err().cloned();
            if let Err(source) = result {
                failures.push(ServiceStopFailure {
                    service_id: service_id.clone(),
                    source,
                });
            }
        }
        if let Some(service) = self.services.get(root) {
            service.recovery.lock().await.status.propagation_errors = failures.clone();
        }
        failures
    }

    async fn restart(
        &self,
        service_id: &ServiceId,
        restart: PendingRestart,
        pending: &mut HashMap<ServiceId, PendingRestart>,
    ) {
        let Some(service) = self.services.get(service_id) else {
            return;
        };
        if service.lifecycle.restart_stamp().await != (restart.generation, restart.stop_revision)
            || service.lifecycle.state().await != ProcessState::Failed
        {
            return;
        }
        let options = {
            let mut recovery = service.recovery.lock().await;
            if recovery.manual_revision != restart.manual_revision
                || recovery.status.policy != RestartPolicy::OnFailure
                || recovery.status.blocked_by.is_some()
                || recovery.stop_requested
                || recovery.status.restart_attempts >= MAX_RESTART_ATTEMPTS
            {
                return;
            }
            let Some(options) = recovery.options else {
                return;
            };
            recovery.status.restart_attempts += 1;
            options
        };
        let failures = self.propagate(service_id, options.shutdown_timeout).await;
        if !failures.is_empty() {
            let mut recovery = service.recovery.lock().await;
            recovery.status.last_error = failures.first().map(|failure| failure.source.clone());
            recovery.status.propagation_errors = failures;
            if recovery.status.restart_attempts < MAX_RESTART_ATTEMPTS {
                pending.insert(
                    service_id.clone(),
                    PendingRestart {
                        due: Instant::now() + RESTART_DELAY,
                        ..restart
                    },
                );
            }
            return;
        }
        if let Some(dependencies) = self.graph.dependencies(service_id) {
            for dependency_id in dependencies {
                if let Some(dependency) = self.services.get(dependency_id)
                    && (dependency.lifecycle.state().await != ProcessState::Running
                        || (matches!(
                            options.dependency_readiness,
                            DependencyReadiness::Configured
                        ) && !dependency.lifecycle.dependency_ready()))
                {
                    let result = service
                        .lifecycle
                        .dependency_failed(dependency_id, options.shutdown_timeout)
                        .await;
                    let mut recovery = service.recovery.lock().await;
                    recovery.status.blocked_by = Some(dependency_id.clone());
                    recovery.status.last_error = result.err();
                    return;
                }
            }
        }
        let result = service
            .lifecycle
            .restart_after_failure(
                options.startup_timeout,
                options.shutdown_timeout,
                &self.shutdown,
                (restart.generation, restart.stop_revision),
            )
            .await;
        if let Err(error) = &result
            && *error != LifecycleError::Cancelled
            && service.lifecycle.restart_stamp().await
                == (restart.generation, restart.stop_revision)
        {
            let recovery = service.recovery.lock().await;
            if recovery.status.restart_attempts < MAX_RESTART_ATTEMPTS {
                pending.insert(
                    service_id.clone(),
                    PendingRestart {
                        due: Instant::now() + RESTART_DELAY,
                        ..restart
                    },
                );
            }
        }
        service.recovery.lock().await.status.last_error = result.err();
    }
}
