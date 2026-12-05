use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex as StdMutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::{Mutex, watch};

use super::{
    ApplicationError, CancellationToken, ProcessOutputSink, ProjectDraft, ProjectOrchestrator,
    ProjectRepository, ProjectSummary, StartOptions,
};
use crate::domain::{ProcessState, Project, ProjectId, Service, ServiceAdapter, ServiceId};

mod status;
#[cfg(test)]
mod tests;
pub use status::{
    ProjectRuntimeStatus, RuntimeAction, RuntimeIssue, RuntimeOperation, RuntimeResult,
    ServiceRuntimeStatus,
};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeControlError {
    #[error(transparent)]
    Project(#[from] ApplicationError),
    #[error("A project operation is already running")]
    Busy,
    #[error("Stop all services before editing this configuration")]
    ConfigurationInUse,
    #[error("Application shutdown is in progress")]
    Closing,
    #[error("Service request is invalid")]
    InvalidRequest,
    #[error("The configured adapter is unavailable")]
    UnsupportedAdapter,
}

struct ActiveOperation {
    operation: RuntimeOperation,
    cancellation: CancellationToken,
}

struct ManagedProject<A: ServiceAdapter> {
    configuration: Project,
    orchestrator: ProjectOrchestrator<A>,
    active: StdMutex<Option<ActiveOperation>>,
    result: StdMutex<Option<RuntimeResult>>,
}

struct OperationGuard<A: ServiceAdapter> {
    project: Arc<ManagedProject<A>>,
    changes: watch::Sender<u64>,
}

impl<A: ServiceAdapter> Drop for OperationGuard<A> {
    fn drop(&mut self) {
        *self
            .project
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }
}

pub struct RuntimeController<A: ServiceAdapter> {
    projects: Mutex<HashMap<ProjectId, Arc<ManagedProject<A>>>>,
    adapter_for: Arc<dyn Fn(&Service) -> A + Send + Sync>,
    output_sink: Arc<dyn ProcessOutputSink>,
    options: StartOptions,
    shutdown_timeout: Duration,
    changes: watch::Sender<u64>,
    closing: AtomicBool,
    shutdown_failed: AtomicBool,
}

impl<A: ServiceAdapter + 'static> RuntimeController<A> {
    pub fn new(
        adapter_for: impl Fn(&Service) -> A + Send + Sync + 'static,
        output_sink: Arc<dyn ProcessOutputSink>,
        options: StartOptions,
        shutdown_timeout: Duration,
    ) -> Self {
        Self {
            projects: Mutex::new(HashMap::new()),
            adapter_for: Arc::new(adapter_for),
            output_sink,
            options,
            shutdown_timeout,
            changes: watch::channel(0).0,
            closing: AtomicBool::new(false),
            shutdown_failed: AtomicBool::new(false),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn changed(&self) {
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }

    async fn managed<R: ProjectRepository>(
        &self,
        projects: &mut HashMap<ProjectId, Arc<ManagedProject<A>>>,
        repository: &R,
        id: &ProjectId,
    ) -> Result<Arc<ManagedProject<A>>, RuntimeControlError> {
        if let Some(project) = projects.get(id) {
            return Ok(project.clone());
        }
        let configuration = repository
            .find(id)
            .await
            .map_err(ApplicationError::from)?
            .ok_or_else(|| ApplicationError::ProjectNotFound(id.as_str().to_owned()))?;
        let orchestrator = ProjectOrchestrator::with_runtime_changes(
            configuration.clone(),
            |service| (self.adapter_for)(service),
            self.output_sink.clone(),
            self.changes.clone(),
        )
        .map_err(|_| RuntimeControlError::UnsupportedAdapter)?;
        let project = Arc::new(ManagedProject {
            configuration,
            orchestrator,
            active: StdMutex::new(None),
            result: StdMutex::new(None),
        });
        projects.insert(id.clone(), project.clone());
        Ok(project)
    }

    pub async fn status<R: ProjectRepository>(
        &self,
        repository: &R,
        id: ProjectId,
    ) -> Result<ProjectRuntimeStatus, RuntimeControlError> {
        let projects = self.projects.lock().await;
        if let Some(project) = projects.get(&id) {
            return Ok(self.snapshot(project));
        }
        let configuration = repository
            .find(&id)
            .await
            .map_err(ApplicationError::from)?
            .ok_or_else(|| ApplicationError::ProjectNotFound(id.as_str().to_owned()))?;
        let supported = configuration
            .services()
            .iter()
            .all(|service| service.adapter() == &(self.adapter_for)(service).kind());
        let closing = self.closing.load(Ordering::SeqCst);
        let services: Vec<_> = configuration
            .services()
            .iter()
            .map(|service| ServiceRuntimeStatus {
                health: crate::domain::HealthSnapshot::default(),
                service_id: service.id().clone(),
                state: ProcessState::Stopped,
                readiness: service.readiness_policy().evaluate(
                    ProcessState::Stopped,
                    &crate::domain::HealthSnapshot::default(),
                ),
                port_conflict: None,
                process_id: None,
                last_exit: None,
                last_error: None,
                can_start: !closing && supported && service.enabled(),
                can_stop: false,
                can_restart: false,
            })
            .collect();
        Ok(ProjectRuntimeStatus {
            version: 1,
            revision: self.changes.borrow().to_string(),
            project_id: id,
            operation: None,
            last_result: None,
            can_run_all: services.iter().any(|service| service.can_start),
            can_stop_all: false,
            can_edit_configuration: !closing,
            services,
            closing,
            shutdown_failed: self.shutdown_failed.load(Ordering::SeqCst),
            execution_unavailable: if supported {
                None
            } else {
                Some(
                    "This project contains an adapter that is not available yet. Update its configuration before starting services.",
                )
            },
        })
    }

    fn snapshot(&self, project: &ManagedProject<A>) -> ProjectRuntimeStatus {
        let revision = self.changes.borrow().to_string();
        let operation = project
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|active| active.operation.clone());
        let closing = self.closing.load(Ordering::SeqCst);
        let idle = operation.is_none() && !closing;
        let mut configuration_in_use = operation.is_some();
        let mut services = Vec::new();
        for service in project.configuration.services() {
            let Some(lifecycle) = project.orchestrator.lifecycle(service.id()) else {
                continue;
            };
            let snapshot = lifecycle.snapshot();
            configuration_in_use |=
                snapshot.state != ProcessState::Stopped || snapshot.cleanup_required;
            let startable = service.enabled();
            services.push(ServiceRuntimeStatus {
                health: snapshot.health,
                service_id: service.id().clone(),
                state: snapshot.state,
                readiness: snapshot.readiness,
                port_conflict: snapshot
                    .last_error
                    .as_ref()
                    .filter(|error| error.kind == crate::domain::AdapterErrorKind::PortConflict)
                    .and_then(|error| error.port.clone()),
                process_id: if matches!(
                    snapshot.state,
                    ProcessState::Running | ProcessState::Stopping
                ) {
                    snapshot.identity.and_then(|identity| identity.process_id)
                } else {
                    None
                },
                last_exit: snapshot.last_exit,
                last_error: snapshot
                    .last_error
                    .map(|error| RuntimeIssue::adapter(service.id().clone(), &error.kind)),
                can_start: idle
                    && startable
                    && matches!(snapshot.state, ProcessState::Stopped | ProcessState::Failed),
                can_stop: idle && snapshot.state != ProcessState::Stopped,
                can_restart: idle
                    && startable
                    && matches!(snapshot.state, ProcessState::Running | ProcessState::Failed),
            });
        }
        let can_run_all = idle && services.iter().any(|service| service.can_start);
        let can_stop_all = !closing
            && (services
                .iter()
                .any(|service| service.state != ProcessState::Stopped)
                || operation.as_ref().is_some_and(|operation| {
                    matches!(
                        operation.action,
                        RuntimeAction::Start | RuntimeAction::Restart | RuntimeAction::RunAll
                    )
                }))
            && !operation.as_ref().is_some_and(|operation| {
                matches!(
                    operation.action,
                    RuntimeAction::Stop | RuntimeAction::StopAll
                )
            });
        ProjectRuntimeStatus {
            version: 1,
            revision,
            project_id: project.configuration.id().clone(),
            operation,
            last_result: project
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            services,
            can_run_all,
            can_stop_all,
            can_edit_configuration: idle && !configuration_in_use,
            closing,
            shutdown_failed: self.shutdown_failed.load(Ordering::SeqCst),
            execution_unavailable: None,
        }
    }

    pub async fn control<R: ProjectRepository>(
        &self,
        repository: &R,
        id: ProjectId,
        action: RuntimeAction,
        service_id: Option<ServiceId>,
    ) -> Result<ProjectRuntimeStatus, RuntimeControlError> {
        if matches!(
            action,
            RuntimeAction::Start | RuntimeAction::Stop | RuntimeAction::Restart
        ) != service_id.is_some()
        {
            return Err(RuntimeControlError::InvalidRequest);
        }
        let mut changes = self.subscribe();
        let (project, cancellation, guard) = loop {
            if self.closing.load(Ordering::SeqCst) {
                return Err(RuntimeControlError::Closing);
            }
            let mut projects = self.projects.lock().await;
            if self.closing.load(Ordering::SeqCst) {
                return Err(RuntimeControlError::Closing);
            }
            let project = self.managed(&mut projects, repository, &id).await?;
            if service_id
                .as_ref()
                .is_some_and(|id| project.orchestrator.lifecycle(id).is_none())
            {
                return Err(RuntimeControlError::InvalidRequest);
            }
            let cancellation = CancellationToken::new();
            let wait = {
                let mut active = project
                    .active
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if let Some(current) = active.as_ref() {
                    if action != RuntimeAction::StopAll
                        || matches!(
                            current.operation.action,
                            RuntimeAction::Stop | RuntimeAction::StopAll
                        )
                    {
                        return Err(RuntimeControlError::Busy);
                    }
                    current.cancellation.cancel();
                    true
                } else {
                    *active = Some(ActiveOperation {
                        operation: RuntimeOperation {
                            action,
                            service_id: service_id.clone(),
                        },
                        cancellation: cancellation.clone(),
                    });
                    false
                }
            };
            drop(projects);
            if wait {
                if changes.changed().await.is_err() {
                    return Err(RuntimeControlError::Closing);
                }
                continue;
            }
            let guard = OperationGuard {
                project: project.clone(),
                changes: self.changes.clone(),
            };
            *project
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            self.changed();
            break (project, cancellation, guard);
        };
        let selected: Vec<_> = service_id.into_iter().collect();
        let result = match action {
            RuntimeAction::Start => project
                .orchestrator
                .start_selected(&selected, self.options, &cancellation)
                .await
                .map(|_| ()),
            RuntimeAction::Restart => project
                .orchestrator
                .restart_selected(&selected, self.options, &cancellation)
                .await
                .map(|_| ()),
            RuntimeAction::RunAll => project
                .orchestrator
                .run_all(self.options, &cancellation)
                .await
                .map(|_| ()),
            RuntimeAction::Stop => project
                .orchestrator
                .stop_selected(&selected, self.shutdown_timeout, &cancellation)
                .await
                .map(|_| ()),
            RuntimeAction::StopAll => project
                .orchestrator
                .stop_all(self.shutdown_timeout, &cancellation)
                .await
                .map(|_| ()),
        };
        *project
            .result
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(RuntimeResult::new(action, result));
        drop(guard);
        Ok(self.snapshot(&project))
    }

    async fn invalidate(
        &self,
        projects: &mut HashMap<ProjectId, Arc<ManagedProject<A>>>,
        id: &ProjectId,
    ) -> Result<(), RuntimeControlError> {
        if self.closing.load(Ordering::SeqCst) {
            return Err(RuntimeControlError::Closing);
        }
        if let Some(project) = projects.get(id) {
            if !self.snapshot(project).can_edit_configuration {
                return Err(RuntimeControlError::ConfigurationInUse);
            }
            self.drain_output(project)
                .await
                .map_err(|_| RuntimeControlError::Busy)?;
            project
                .orchestrator
                .shutdown_supervision()
                .await
                .map_err(|_| RuntimeControlError::Busy)?;
        }
        projects.remove(id);
        self.changed();
        Ok(())
    }

    pub async fn update_project<R: ProjectRepository>(
        &self,
        repository: &R,
        draft: ProjectDraft,
    ) -> Result<ProjectSummary, RuntimeControlError> {
        let id = ProjectId::new(draft.id()).map_err(ApplicationError::from)?;
        let mut projects = self.projects.lock().await;
        self.invalidate(&mut projects, &id).await?;
        Ok(super::update_project(repository, draft).await?)
    }

    pub async fn remove_project<R: ProjectRepository>(
        &self,
        repository: &R,
        id: String,
    ) -> Result<(), RuntimeControlError> {
        let project_id = ProjectId::new(id.clone()).map_err(ApplicationError::from)?;
        let mut projects = self.projects.lock().await;
        self.invalidate(&mut projects, &project_id).await?;
        Ok(super::remove_project(repository, id).await?)
    }

    pub async fn shutdown(&self) -> bool {
        self.closing.store(true, Ordering::SeqCst);
        self.changed();
        let mut changes = self.subscribe();
        let projects: Vec<_> = self.projects.lock().await.values().cloned().collect();
        for project in &projects {
            loop {
                let active = {
                    let active = project
                        .active
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    active.as_ref().map(|active| active.cancellation.clone())
                };
                let Some(active) = active else {
                    break;
                };
                active.cancel();
                if changes.changed().await.is_err() {
                    return false;
                }
            }
        }
        let mut success = true;
        for project in &projects {
            let result = project
                .orchestrator
                .stop_all(self.shutdown_timeout, &CancellationToken::new())
                .await
                .map(|_| ());
            success &= result.is_ok();
            *project
                .result
                .lock()
                .unwrap_or_else(PoisonError::into_inner) =
                Some(RuntimeResult::new(RuntimeAction::StopAll, result));
        }
        if success {
            for project in &projects {
                success &= self.drain_output(project).await.is_ok();
            }
        }
        if success {
            for project in &projects {
                success &= project.orchestrator.shutdown_supervision().await.is_ok();
            }
        }
        self.shutdown_failed.store(!success, Ordering::SeqCst);
        if !success {
            self.closing.store(false, Ordering::SeqCst);
        }
        self.changed();
        success
    }

    async fn drain_output(&self, project: &ManagedProject<A>) -> Result<(), super::LifecycleError> {
        for service in project.configuration.services() {
            if let Some(lifecycle) = project.orchestrator.lifecycle(service.id()) {
                lifecycle.drain_output(self.shutdown_timeout).await?;
            }
        }
        Ok(())
    }
}
