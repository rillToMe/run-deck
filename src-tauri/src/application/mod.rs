mod logs;
mod project_orchestrator;
mod project_repository;
mod projects;
mod runtime;
mod service_lifecycle;

pub use logs::{
    LogStyle, LogStyleRange, MAX_LOG_CONTENT_BYTES, MAX_LOG_ENTRIES, MAX_LOG_ENTRY_DISPLAY_BYTES,
    MAX_LOG_ENTRY_LINES, MAX_LOG_STYLE_RANGES, PersistedLogEvent, ProcessLogReader,
    ServiceLogError, ServiceLogSnapshot, get_service_logs,
};
pub use runtime::{ProjectRuntimeStatus, RuntimeAction, RuntimeControlError, RuntimeController};

pub use project_orchestrator::{
    DependencyReadiness, OrchestrationError, ProjectOrchestrator, RecoveryStatus, RestartPolicy,
    ServiceStart, ServiceStartFailure, ServiceStopBlocked, ServiceStopFailure, StartOptions,
    StartReport, StopReport,
};
pub use project_repository::ProjectRepository;
pub use projects::{
    ApplicationError, ProjectDraft, ProjectSummary, create_project, list_projects, remove_project,
    select_project, update_project, validate_project,
};
pub use service_lifecycle::{
    CancellationToken, LifecycleError, ProcessOutputCapture, ProcessOutputSink, ServiceLifecycle,
};
