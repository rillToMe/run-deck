use std::{
    collections::{HashMap, HashSet, VecDeque},
    num::NonZeroUsize,
    sync::Arc,
    time::Duration,
};

use thiserror::Error;
use tokio::{sync::Mutex, task::JoinSet};

use super::{CancellationToken, LifecycleError, ProcessOutputSink, ServiceLifecycle};
use crate::domain::{
    AdapterKind, DependencyGraph, DomainError, ProcessIdentity, ProcessState, Project, ProjectId,
    Service, ServiceAdapter, ServiceId,
};

#[derive(Clone, Copy, Debug)]
pub enum DependencyReadiness {
    ProcessRunning,
}

#[derive(Clone, Copy, Debug)]
pub struct StartOptions {
    max_parallelism: NonZeroUsize,
    startup_timeout: Duration,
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
            dependency_readiness,
        })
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
    #[error("Service {service_id:?} left Running during startup: {state:?}")]
    ExitedDuringStartup {
        service_id: ServiceId,
        state: ProcessState,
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
    #[error("Project startup was cancelled")]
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
}

struct ManagedService<A: ServiceAdapter> {
    enabled: bool,
    lifecycle: Arc<ServiceLifecycle<A>>,
}

struct PlannedService<A: ServiceAdapter> {
    id: ServiceId,
    lifecycle: Arc<ServiceLifecycle<A>>,
    dependencies: Vec<usize>,
}

pub struct ProjectOrchestrator<A: ServiceAdapter> {
    project_id: ProjectId,
    graph: DependencyGraph,
    services: HashMap<ServiceId, ManagedService<A>>,
    operation: Mutex<()>,
}

impl<A: ServiceAdapter + 'static> ProjectOrchestrator<A> {
    pub fn new(
        project: Project,
        mut adapter_for: impl FnMut(&Service) -> A,
        output_sink: Arc<dyn ProcessOutputSink>,
    ) -> Result<Self, OrchestrationError> {
        project.validate()?;
        let graph = DependencyGraph::new(project.services())?;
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
                    lifecycle: Arc::new(ServiceLifecycle::with_output_sink(
                        project.id().clone(),
                        service.clone(),
                        adapter,
                        output_sink.clone(),
                    )),
                },
            );
        }
        Ok(Self {
            project_id: project.id().clone(),
            graph,
            services,
            operation: Mutex::new(()),
        })
    }

    pub fn lifecycle(&self, service_id: &ServiceId) -> Option<&ServiceLifecycle<A>> {
        self.services
            .get(service_id)
            .map(|service| service.lifecycle.as_ref())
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
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(OrchestrationError::Cancelled),
            operation = self.operation.lock() => operation,
        };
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
                Ok((_, Err(error))) => failures.push(error),
                Err(error) => failures.push(ServiceStartFailure::Task(error)),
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

async fn start_service<A: ServiceAdapter>(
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
    for (dependency_id, dependency) in dependencies {
        let state = dependency.state().await;
        match options.dependency_readiness {
            DependencyReadiness::ProcessRunning if state != ProcessState::Running => {
                return Err(ServiceStartFailure::DependencyNotRunning {
                    service_id,
                    dependency_id,
                    state,
                });
            }
            DependencyReadiness::ProcessRunning => {}
        }
    }
    let already_running = lifecycle.state().await == ProcessState::Running;
    let identity = if already_running {
        lifecycle
            .process_identity()
            .await
            .ok_or(LifecycleError::ProcessIdentityUnavailable)
    } else {
        lifecycle.start(options.startup_timeout, cancellation).await
    }
    .map_err(|source| ServiceStartFailure::Lifecycle {
        service_id: service_id.clone(),
        source,
    })?;
    let state = lifecycle.state().await;
    if state != ProcessState::Running {
        return Err(ServiceStartFailure::ExitedDuringStartup { service_id, state });
    }
    Ok(ServiceStart {
        service_id,
        process_identity: identity,
        already_running,
    })
}

#[cfg(test)]
mod tests;
