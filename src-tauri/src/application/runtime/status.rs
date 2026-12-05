use serde::{Deserialize, Serialize};

use crate::application::{LifecycleError, OrchestrationError, ServiceStartFailure};
use crate::domain::{AdapterErrorKind, ProcessExit, ProcessState, ServiceId};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeAction {
    Start,
    Stop,
    Restart,
    RunAll,
    StopAll,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeIssue {
    pub service_id: Option<ServiceId>,
    pub code: &'static str,
    pub message: &'static str,
}

impl RuntimeIssue {
    pub(super) fn adapter(service_id: ServiceId, kind: &AdapterErrorKind) -> Self {
        let (code, message) = match kind {
            AdapterErrorKind::ExecutableNotFound => (
                "executable_not_found",
                "Executable was not found. Check its path or PATH setting.",
            ),
            AdapterErrorKind::PermissionDenied => (
                "permission_denied",
                "Execution was denied. Check executable and directory permissions.",
            ),
            AdapterErrorKind::InvalidConfiguration => (
                "invalid_configuration",
                "Execution configuration is invalid. Check executable, working directory, and environment.",
            ),
            AdapterErrorKind::Unsupported => (
                "unsupported",
                "This configuration requires an adapter or credential provider that is not available yet.",
            ),
            AdapterErrorKind::Timeout => (
                "timeout",
                "The operation timed out. Retry cleanup before starting another process.",
            ),
            AdapterErrorKind::ReadinessTimeout => (
                "readiness_timeout",
                "The service did not become ready before the startup timeout. Check its health configuration and logs, then restart or stop it.",
            ),
            AdapterErrorKind::DependencyFailed => (
                "dependency_failed",
                "A required service is unavailable. Start the dependency before retrying.",
            ),
            AdapterErrorKind::PortConflict => {
                ("port_conflict", "A configured port is already in use.")
            }
            AdapterErrorKind::Io => (
                "process_io",
                "A process operation failed. Check executable and working directory access.",
            ),
            AdapterErrorKind::Other => (
                "process_failed",
                "The process exited unsuccessfully or could not be managed. Check its exit result and retry cleanup.",
            ),
        };
        Self {
            service_id: Some(service_id),
            code,
            message,
        }
    }

    fn lifecycle(service_id: ServiceId, error: &LifecycleError) -> Self {
        match error {
            LifecycleError::Adapter(error) => Self::adapter(service_id, &error.kind),
            LifecycleError::Timeout { .. } => Self::adapter(service_id, &AdapterErrorKind::Timeout),
            LifecycleError::Cancelled => Self {
                service_id: Some(service_id),
                code: "cancelled",
                message: "The operation was cancelled.",
            },
            _ => Self::adapter(service_id, &AdapterErrorKind::Other),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeOperation {
    pub action: RuntimeAction,
    pub service_id: Option<ServiceId>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeResult {
    pub action: RuntimeAction,
    pub outcome: &'static str,
    pub issues: Vec<RuntimeIssue>,
}

impl RuntimeResult {
    pub(super) fn new(action: RuntimeAction, result: Result<(), OrchestrationError>) -> Self {
        let mut value = Self {
            action,
            outcome: "succeeded",
            issues: Vec::new(),
        };
        let Err(error) = result else {
            return value;
        };
        value.outcome = "failed";
        match error {
            OrchestrationError::StartupFailed { started, failures, cancelled, .. } => {
                if cancelled { value.outcome = "cancelled"; }
                else if !started.is_empty() { value.outcome = "partial"; }
                for failure in failures {
                    match failure {
                        ServiceStartFailure::Lifecycle { service_id, source } | ServiceStartFailure::DependencyCleanup { service_id, source } => value.issues.push(RuntimeIssue::lifecycle(service_id, &source)),
                        ServiceStartFailure::DependencyNotRunning { service_id, .. } => value.issues.push(RuntimeIssue::adapter(service_id, &AdapterErrorKind::DependencyFailed)),
                        ServiceStartFailure::DependencyNotReady { service_id, .. } => value.issues.push(RuntimeIssue { service_id: Some(service_id), code: "dependency_not_ready", message: "A required service is not ready. Wait for its configured readiness check before starting this service." }),
                        ServiceStartFailure::ExitedDuringStartup { service_id, .. } => value.issues.push(RuntimeIssue::adapter(service_id, &AdapterErrorKind::Other)),
                        ServiceStartFailure::Task(_) => value.issues.push(RuntimeIssue { service_id: None, code: "task_failed", message: "A startup task failed. Refresh state and stop managed services before retrying." }),
                    }
                }
            }
            OrchestrationError::StopFailed { report, .. } => {
                if report.cancelled { value.outcome = "cancelled"; }
                else if !report.stopped.is_empty() { value.outcome = "partial"; }
                value.issues.extend(report.failures.into_iter().map(|failure| RuntimeIssue::lifecycle(failure.service_id, &failure.source)));
                value.issues.extend(report.blocked.into_iter().map(|blocked| RuntimeIssue { service_id: Some(blocked.service_id), code: "stop_blocked", message: "A dependent service could not be stopped. This dependency remains managed; retry Stop All." }));
            }
            OrchestrationError::RestartFailed { failures, cancelled, .. } => {
                if cancelled { value.outcome = "cancelled"; }
                value.issues.extend(failures.into_iter().map(|failure| RuntimeIssue::lifecycle(failure.service_id, &failure.source)));
            }
            OrchestrationError::ServiceDisabled(id) => value.issues.push(RuntimeIssue { service_id: Some(id), code: "service_disabled", message: "This service or a required dependency is disabled. Enable it before starting." }),
            OrchestrationError::Cancelled => value.outcome = "cancelled",
            _ => value.issues.push(RuntimeIssue { service_id: None, code: "operation_failed", message: "The service operation could not complete. Refresh state and check the project configuration." }),
        }
        value
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRuntimeStatus {
    pub health: crate::domain::HealthSnapshot,
    pub service_id: ServiceId,
    pub state: ProcessState,
    pub readiness: crate::domain::ReadinessState,
    pub port_conflict: Option<crate::domain::ListenPort>,
    pub process_id: Option<u32>,
    pub last_exit: Option<ProcessExit>,
    pub last_error: Option<RuntimeIssue>,
    pub can_start: bool,
    pub can_stop: bool,
    pub can_restart: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRuntimeStatus {
    pub version: u8,
    pub revision: String,
    pub project_id: crate::domain::ProjectId,
    pub operation: Option<RuntimeOperation>,
    pub last_result: Option<RuntimeResult>,
    pub services: Vec<ServiceRuntimeStatus>,
    pub can_run_all: bool,
    pub can_stop_all: bool,
    pub can_edit_configuration: bool,
    pub closing: bool,
    pub shutdown_failed: bool,
    pub execution_unavailable: Option<&'static str>,
}
