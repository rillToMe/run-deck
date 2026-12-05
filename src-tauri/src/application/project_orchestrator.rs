use std::{
    collections::{HashMap, HashSet, VecDeque},
    num::NonZeroUsize,
    sync::Arc,
    time::Duration,
};

use thiserror::Error;
use tokio::{
    sync::{Mutex, Notify},
    task::{JoinHandle, JoinSet},
};

mod shutdown;
mod supervision;

pub use shutdown::{ServiceStopBlocked, StopReport};
use supervision::{RecoveryControl, Supervisor};
pub use supervision::{RecoveryStatus, RestartPolicy, ServiceStopFailure};

use super::{CancellationToken, LifecycleError, ProcessOutputSink, ServiceLifecycle};
use crate::domain::{
    AdapterKind, DependencyGraph, DomainError, ProcessIdentity, ProcessState, Project, ProjectId,
    Service, ServiceAdapter, ServiceId,
};

#[derive(Clone, Copy, Debug)]
pub enum DependencyReadiness {
    ProcessRunning,
    Configured,
}

#[derive(Clone, Copy, Debug)]
pub struct StartOptions {
    max_parallelism: NonZeroUsize,
    startup_timeout: Duration,
    shutdown_timeout: Duration,
    dependency_readiness: DependencyReadiness,
}

impl StartOptions {
    pub fn new(
        max_parallelism: usize,
        startup_timeout: Duration,
        dependency_readiness: DependencyReadiness,
    ) -> Result<Self, OrchestrationError> {
        let max_parallelism =
            NonZeroUsize::new(max_parallelism).ok_or(OrchestrationError::InvalidParallelism)?;
        if startup_timeout.is_zero()
            || std::time::Instant::now()
                .checked_add(startup_timeout)
                .is_none()
        {
            return Err(OrchestrationError::InvalidStartupTimeout);
        }
        Ok(Self {
            max_parallelism,
            startup_timeout,
            shutdown_timeout: startup_timeout,
            dependency_readiness,
        })
    }

    pub fn with_shutdown_timeout(mut self, timeout: Duration) -> Result<Self, OrchestrationError> {
        if timeout.is_zero() || std::time::Instant::now().checked_add(timeout).is_none() {
            return Err(OrchestrationError::InvalidShutdownTimeout);
        }
        self.shutdown_timeout = timeout;
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceStart {
    pub service_id: ServiceId,
    pub process_identity: ProcessIdentity,
    pub already_running: bool,
}

#[derive(Debug)]
pub struct StartReport {
    pub services: Vec<ServiceStart>,
}

#[derive(Debug, Error)]
pub enum ServiceStartFailure {
    #[error("Service {service_id:?} failed to start: {source}")]
    Lifecycle {
        service_id: ServiceId,
        #[source]
        source: LifecycleError,
    },
    #[error(
        "Service {service_id:?} requires running dependency {dependency_id:?}, found {state:?}"
    )]
    DependencyNotRunning {
        service_id: ServiceId,
        dependency_id: ServiceId,
        state: ProcessState,
    },
    #[error("Service {service_id:?} requires ready dependency {dependency_id:?}")]
    DependencyNotReady {
        service_id: ServiceId,
        dependency_id: ServiceId,
    },
    #[error("Service {service_id:?} left Running during startup: {state:?}")]
    ExitedDuringStartup {
        service_id: ServiceId,
        state: ProcessState,
    },
    #[error("Could not stop dependent service {service_id:?}: {source}")]
    DependencyCleanup {
        service_id: ServiceId,
        #[source]
        source: LifecycleError,
    },
    #[error("Service startup task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

#[derive(Debug, Error)]
pub enum OrchestrationError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("Startup parallelism must be greater than zero")]
    InvalidParallelism,
    #[error("Startup timeout must be positive and representable")]
    InvalidStartupTimeout,
    #[error("Shutdown timeout must be positive and representable")]
    InvalidShutdownTimeout,
    #[error("Project supervision has stopped")]
    SupervisionStopped,
    #[error("Project supervision task failed: {0}")]
    SupervisionTaskFailed(#[source] tokio::task::JoinError),
    #[error("Service was not found: {0:?}")]
    ServiceNotFound(ServiceId),
    #[error("Service is disabled: {0:?}")]
    ServiceDisabled(ServiceId),
    #[error("Service {service_id:?} requires adapter {configured:?}, received {actual:?}")]
    AdapterMismatch {
        service_id: ServiceId,
        configured: AdapterKind,
        actual: AdapterKind,
    },
    #[error("Project operation was cancelled")]
    Cancelled,
    #[error(
        "Project {project_id:?} startup did not complete (cancelled: {cancelled}): {failures:?}"
    )]
    StartupFailed {
        project_id: ProjectId,
        started: Vec<ServiceStart>,
        not_started: Vec<ServiceId>,
        cancelled: bool,
        failures: Vec<ServiceStartFailure>,
    },
    #[error(
        "Project {project_id:?} restart did not complete (cancelled: {cancelled}): {failures:?}"
    )]
    RestartFailed {
        project_id: ProjectId,
        stopped: Vec<ServiceId>,
        cancelled: bool,
        failures: Vec<ServiceStopFailure>,
    },
    #[error("Project {project_id:?} shutdown did not complete: {report:?}")]
    StopFailed {
        project_id: ProjectId,
        report: Box<StopReport>,
    },
}

struct ManagedService<A: ServiceAdapter> {
    enabled: bool,
    lifecycle: Arc<ServiceLifecycle<A>>,
    recovery: Mutex<RecoveryControl>,
}

struct PlannedService<A: ServiceAdapter> {
    id: ServiceId,
    lifecycle: Arc<ServiceLifecycle<A>>,
    dependencies: Vec<usize>,
}

pub struct ProjectOrchestrator<A: ServiceAdapter> {
    project_id: ProjectId,
    graph: Arc<DependencyGraph>,
    services: Arc<HashMap<ServiceId, ManagedService<A>>>,
    operation: Arc<Mutex<()>>,
    notifications: Arc<Notify>,
    supervisor: Mutex<Option<JoinHandle<()>>>,
    shutdown: CancellationToken,
}

impl<A: ServiceAdapter + 'static> ProjectOrchestrator<A> {
    pub fn new(
        project: Project,
        adapter_for: impl FnMut(&Service) -> A,
        output_sink: Arc<dyn ProcessOutputSink>,
    ) -> Result<Self, OrchestrationError> {
        Self::with_runtime_changes(
            project,
            adapter_for,
            output_sink,
            tokio::sync::watch::channel(0).0,
        )
    }

    pub(crate) fn with_runtime_changes(
        project: Project,
        mut adapter_for: impl FnMut(&Service) -> A,
        output_sink: Arc<dyn ProcessOutputSink>,
        changes: tokio::sync::watch::Sender<u64>,
    ) -> Result<Self, OrchestrationError> {
        project.validate()?;
        let graph = DependencyGraph::new(project.services())?;
        let notifications = Arc::new(Notify::new());
        let mut services = HashMap::with_capacity(project.services().len());
        for service in project.services() {
            let adapter = adapter_for(service);
            let actual = adapter.kind();
            if &actual != service.adapter() {
                return Err(OrchestrationError::AdapterMismatch {
                    service_id: service.id().clone(),
                    configured: service.adapter().clone(),
                    actual,
                });
            }
            services.insert(
                service.id().clone(),
                ManagedService {
                    enabled: service.enabled(),
                    lifecycle: Arc::new(ServiceLifecycle::with_notifications(
                        project.id().clone(),
                        service.clone(),
                        adapter,
                        output_sink.clone(),
                        notifications.clone(),
                        changes.clone(),
                    )),
                    recovery: Mutex::new(RecoveryControl::default()),
                },
            );
        }
        Ok(Self {
            project_id: project.id().clone(),
            graph: Arc::new(graph),
            services: Arc::new(services),
            operation: Arc::new(Mutex::new(())),
            notifications,
            supervisor: Mutex::new(None),
            shutdown: CancellationToken::new(),
        })
    }

    pub fn lifecycle(&self, service_id: &ServiceId) -> Option<&ServiceLifecycle<A>> {
        self.services
            .get(service_id)
            .map(|service| service.lifecycle.as_ref())
    }

    pub async fn set_restart_policy(
        &self,
        service_id: &ServiceId,
        policy: RestartPolicy,
    ) -> Result<(), OrchestrationError> {
        let service = self
            .services
            .get(service_id)
            .ok_or_else(|| OrchestrationError::ServiceNotFound(service_id.clone()))?;
        service.recovery.lock().await.status.policy = policy;
        self.notifications.notify_one();
        Ok(())
    }

    pub async fn recovery_status(
        &self,
        service_id: &ServiceId,
    ) -> Result<RecoveryStatus, OrchestrationError> {
        let service = self
            .services
            .get(service_id)
            .ok_or_else(|| OrchestrationError::ServiceNotFound(service_id.clone()))?;
        Ok(service.recovery.lock().await.status.clone())
    }

    pub async fn shutdown_supervision(&self) -> Result<(), OrchestrationError> {
        self.shutdown.cancel();
        let task = self.supervisor.lock().await.take();
        if let Some(task) = task {
            task.await
                .map_err(OrchestrationError::SupervisionTaskFailed)?;
        }
        Ok(())
    }

    async fn ensure_supervision(&self) -> Result<(), OrchestrationError> {
        if self.shutdown.is_cancelled() {
            return Err(OrchestrationError::SupervisionStopped);
        }
        let mut task = self.supervisor.lock().await;
        if self.shutdown.is_cancelled() {
            return Err(OrchestrationError::SupervisionStopped);
        }
        if task.as_ref().is_some_and(|task| task.is_finished()) {
            self.shutdown.cancel();
            if let Some(task) = task.take() {
                task.await
                    .map_err(OrchestrationError::SupervisionTaskFailed)?;
            }
            return Err(OrchestrationError::SupervisionStopped);
        }
        if task.is_none() {
            let supervisor = Supervisor::new(self);
            *task = Some(tokio::spawn(supervisor.run()));
        }
        Ok(())
    }

    pub async fn run_all(
        &self,
        options: StartOptions,
        cancellation: &CancellationToken,
    ) -> Result<StartReport, OrchestrationError> {
        let selected: Vec<_> = self
            .graph
            .topological_order()
            .iter()
            .filter(|id| {
                self.services
                    .get(*id)
                    .is_some_and(|service| service.enabled)
            })
            .cloned()
            .collect();
        self.start_selected(&selected, options, cancellation).await
    }

    pub async fn start_selected(
        &self,
        selected: &[ServiceId],
        options: StartOptions,
        cancellation: &CancellationToken,
    ) -> Result<StartReport, OrchestrationError> {
        let plan = self.plan(selected)?;
        if cancellation.is_cancelled() {
            return Err(OrchestrationError::Cancelled);
        }
        self.ensure_supervision().await?;
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(OrchestrationError::Cancelled),
            _ = self.shutdown.cancelled() => return Err(OrchestrationError::SupervisionStopped),
            operation = self.operation.lock() => operation,
        };
        let failures = self
            .propagate_recorded_failures(&plan, options.shutdown_timeout)
            .await;
        if !failures.is_empty() {
            return Err(OrchestrationError::StartupFailed {
                project_id: self.project_id.clone(),
                started: Vec::new(),
                not_started: plan.iter().map(|service| service.id.clone()).collect(),
                cancelled: cancellation.is_cancelled(),
                failures: failures
                    .into_iter()
                    .map(|failure| ServiceStartFailure::DependencyCleanup {
                        service_id: failure.service_id,
                        source: failure.source,
                    })
                    .collect(),
            });
        }
        self.prepare_manual_start(&plan, options).await;
        self.start_plan(plan, options, cancellation).await
    }

    pub async fn restart_selected(
        &self,
        selected: &[ServiceId],
        options: StartOptions,
        cancellation: &CancellationToken,
    ) -> Result<StartReport, OrchestrationError> {
        let plan = self.plan(selected)?;
        if cancellation.is_cancelled() {
            return Err(OrchestrationError::Cancelled);
        }
        self.ensure_supervision().await?;
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(OrchestrationError::Cancelled),
            _ = self.shutdown.cancelled() => return Err(OrchestrationError::SupervisionStopped),
            operation = self.operation.lock() => operation,
        };
        let failures = self
            .propagate_recorded_failures(&plan, options.shutdown_timeout)
            .await;
        if !failures.is_empty() {
            return Err(OrchestrationError::RestartFailed {
                project_id: self.project_id.clone(),
                stopped: Vec::new(),
                cancelled: cancellation.is_cancelled(),
                failures,
            });
        }
        self.prepare_manual_start(&plan, options).await;
        let selected: HashSet<_> = selected.iter().collect();
        let supervisor = Supervisor::new(self);
        let mut stopped = Vec::new();
        let mut failures = Vec::new();
        for service_id in self.graph.topological_order().iter().rev() {
            if !selected.contains(service_id) {
                continue;
            }
            if cancellation.is_cancelled() {
                break;
            }
            failures.extend(
                supervisor
                    .propagate(service_id, options.shutdown_timeout)
                    .await,
            );
            if !failures.is_empty() {
                break;
            }
            let Some(service) = self.services.get(service_id) else {
                return Err(OrchestrationError::ServiceNotFound(service_id.clone()));
            };
            match service.lifecycle.stop(options.shutdown_timeout).await {
                Ok(()) => stopped.push(service_id.clone()),
                Err(source) => {
                    service.recovery.lock().await.status.last_error = Some(source.clone());
                    failures.push(ServiceStopFailure {
                        service_id: service_id.clone(),
                        source,
                    });
                }
            }
        }
        if !failures.is_empty() || cancellation.is_cancelled() {
            return Err(OrchestrationError::RestartFailed {
                project_id: self.project_id.clone(),
                stopped,
                cancelled: cancellation.is_cancelled(),
                failures,
            });
        }
        self.prepare_manual_start(&plan, options).await;
        self.start_plan(plan, options, cancellation).await
    }

    async fn propagate_recorded_failures(
        &self,
        plan: &[PlannedService<A>],
        timeout: Duration,
    ) -> Vec<ServiceStopFailure> {
        let supervisor = Supervisor::new(self);
        let mut failures = Vec::new();
        for service in plan {
            let stop_requested = match self.services.get(&service.id) {
                Some(managed) => managed.recovery.lock().await.stop_requested,
                None => continue,
            };
            let Some(event) = service.lifecycle.terminal_event().await else {
                continue;
            };
            let (_, stop_revision) = service.lifecycle.restart_stamp().await;
            if !(stop_requested
                && service.lifecycle.state().await == ProcessState::Stopped
                && stop_revision != event.stop_revision)
            {
                failures.extend(supervisor.propagate(&service.id, timeout).await);
            }
        }
        failures
    }

    async fn prepare_manual_start(&self, plan: &[PlannedService<A>], options: StartOptions) {
        for service in plan {
            if let Some(managed) = self.services.get(&service.id) {
                let mut recovery = managed.recovery.lock().await;
                recovery.manual_revision = recovery.manual_revision.wrapping_add(1);
                recovery.options = Some(options);
                recovery.stop_requested = false;
                recovery.status.restart_attempts = 0;
                recovery.status.blocked_by = None;
                recovery.status.last_error = None;
                recovery.status.propagation_errors.clear();
            }
        }
    }

    async fn start_plan(
        &self,
        plan: Vec<PlannedService<A>>,
        options: StartOptions,
        cancellation: &CancellationToken,
    ) -> Result<StartReport, OrchestrationError> {
        let mut remaining: Vec<_> = plan
            .iter()
            .map(|service| service.dependencies.len())
            .collect();
        let mut dependents = vec![Vec::new(); plan.len()];
        for (index, service) in plan.iter().enumerate() {
            for &dependency in &service.dependencies {
                dependents[dependency].push(index);
            }
        }
        let mut ready: VecDeque<_> = remaining
            .iter()
            .enumerate()
            .filter_map(|(index, count)| (*count == 0).then_some(index))
            .collect();
        let mut tasks = JoinSet::new();
        let mut results = vec![None; plan.len()];
        let mut failures = Vec::new();
        let mut failed_roots = Vec::new();

        loop {
            while failures.is_empty()
                && !cancellation.is_cancelled()
                && tasks.len() < options.max_parallelism.get()
            {
                let Some(index) = ready.pop_front() else {
                    break;
                };
                let service = &plan[index];
                let id = service.id.clone();
                let lifecycle = service.lifecycle.clone();
                let dependencies: Vec<_> = service
                    .dependencies
                    .iter()
                    .map(|&dependency| {
                        let service = &plan[dependency];
                        (service.id.clone(), service.lifecycle.clone())
                    })
                    .collect();
                let cancellation = cancellation.clone();
                tasks.spawn(async move {
                    let result =
                        start_service(id, lifecycle, dependencies, options, &cancellation).await;
                    (index, result)
                });
            }

            let Some(result) = tasks.join_next().await else {
                break;
            };
            match result {
                Ok((index, Ok(started))) => {
                    results[index] = Some(started);
                    for &dependent in &dependents[index] {
                        remaining[dependent] -= 1;
                        if remaining[dependent] == 0 {
                            ready.push_back(dependent);
                        }
                    }
                }
                Ok((index, Err(error))) => {
                    if let ServiceStartFailure::DependencyNotRunning { dependency_id, .. }
                    | ServiceStartFailure::DependencyNotReady { dependency_id, .. } = &error
                    {
                        if let Some(service) = self.services.get(&plan[index].id) {
                            service.recovery.lock().await.status.blocked_by =
                                Some(dependency_id.clone());
                        }
                        if let Err(source) = plan[index]
                            .lifecycle
                            .dependency_failed(dependency_id, options.shutdown_timeout)
                            .await
                        {
                            failures.push(ServiceStartFailure::DependencyCleanup {
                                service_id: plan[index].id.clone(),
                                source,
                            });
                        }
                    }
                    if !matches!(
                        error,
                        ServiceStartFailure::Lifecycle {
                            source: LifecycleError::Cancelled,
                            ..
                        }
                    ) {
                        failed_roots.push(index);
                    }
                    failures.push(error);
                }
                Err(error) => failures.push(ServiceStartFailure::Task(error)),
            }
        }

        let supervisor = Supervisor::new(self);
        for index in failed_roots {
            for failure in supervisor
                .propagate(&plan[index].id, options.shutdown_timeout)
                .await
            {
                failures.push(ServiceStartFailure::DependencyCleanup {
                    service_id: failure.service_id,
                    source: failure.source,
                });
            }
        }
        let not_started: Vec<_> = plan
            .iter()
            .zip(&results)
            .filter(|(_, result)| result.is_none())
            .map(|(service, _)| service.id.clone())
            .collect();
        let started = results.into_iter().flatten().collect();
        if failures.is_empty() && not_started.is_empty() {
            Ok(StartReport { services: started })
        } else {
            Err(OrchestrationError::StartupFailed {
                project_id: self.project_id.clone(),
                started,
                not_started,
                cancelled: cancellation.is_cancelled(),
                failures,
            })
        }
    }

    fn plan(&self, selected: &[ServiceId]) -> Result<Vec<PlannedService<A>>, OrchestrationError> {
        let mut included = HashSet::new();
        let mut pending = selected.to_vec();
        while let Some(id) = pending.pop() {
            let service = self
                .services
                .get(&id)
                .ok_or_else(|| OrchestrationError::ServiceNotFound(id.clone()))?;
            if !service.enabled {
                return Err(OrchestrationError::ServiceDisabled(id));
            }
            if included.insert(id.clone()) {
                let dependencies = self
                    .graph
                    .dependencies(&id)
                    .ok_or_else(|| OrchestrationError::ServiceNotFound(id.clone()))?;
                pending.extend(dependencies.iter().cloned());
            }
        }

        let mut plan = Vec::with_capacity(included.len());
        let mut indices = HashMap::with_capacity(included.len());
        for id in self.graph.topological_order() {
            if !included.contains(id) {
                continue;
            }
            let service = self
                .services
                .get(id)
                .ok_or_else(|| OrchestrationError::ServiceNotFound(id.clone()))?;
            let dependencies = self
                .graph
                .dependencies(id)
                .ok_or_else(|| OrchestrationError::ServiceNotFound(id.clone()))?
                .iter()
                .map(|dependency| {
                    indices
                        .get(dependency)
                        .copied()
                        .ok_or_else(|| OrchestrationError::ServiceNotFound(dependency.clone()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            indices.insert(id.clone(), plan.len());
            plan.push(PlannedService {
                id: id.clone(),
                lifecycle: service.lifecycle.clone(),
                dependencies,
            });
        }
        Ok(plan)
    }
}

impl<A: ServiceAdapter> Drop for ProjectOrchestrator<A> {
    fn drop(&mut self) {
        self.shutdown.cancel();
        if let Some(task) = self.supervisor.get_mut().take() {
            task.abort();
        }
    }
}

async fn start_service<A: ServiceAdapter + 'static>(
    service_id: ServiceId,
    lifecycle: Arc<ServiceLifecycle<A>>,
    dependencies: Vec<(ServiceId, Arc<ServiceLifecycle<A>>)>,
    options: StartOptions,
    cancellation: &CancellationToken,
) -> Result<ServiceStart, ServiceStartFailure> {
    if cancellation.is_cancelled() {
        return Err(ServiceStartFailure::Lifecycle {
            service_id,
            source: LifecycleError::Cancelled,
        });
    }
    for (dependency_id, dependency) in &dependencies {
        let state = dependency.state().await;
        if state != ProcessState::Running {
            return Err(ServiceStartFailure::DependencyNotRunning {
                service_id,
                dependency_id: dependency_id.clone(),
                state,
            });
        }
        if matches!(
            options.dependency_readiness,
            DependencyReadiness::Configured
        ) && !dependency.dependency_ready()
        {
            return Err(ServiceStartFailure::DependencyNotReady {
                service_id,
                dependency_id: dependency_id.clone(),
            });
        }
    }
    let (identity, already_running) = lifecycle
        .start_or_reuse(
            options.startup_timeout,
            options.shutdown_timeout,
            cancellation,
        )
        .await
        .map_err(|source| ServiceStartFailure::Lifecycle {
            service_id: service_id.clone(),
            source,
        })?;
    let state = lifecycle.state().await;
    if state != ProcessState::Running {
        return Err(ServiceStartFailure::ExitedDuringStartup { service_id, state });
    }
    for (dependency_id, dependency) in dependencies {
        if matches!(
            options.dependency_readiness,
            DependencyReadiness::Configured
        ) && !dependency.dependency_ready()
        {
            return Err(ServiceStartFailure::DependencyNotReady {
                service_id,
                dependency_id,
            });
        }
    }
    Ok(ServiceStart {
        service_id,
        process_identity: identity,
        already_running,
    })
}

#[cfg(test)]
mod tests;
