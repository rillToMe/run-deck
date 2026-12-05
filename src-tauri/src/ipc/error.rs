use serde::Serialize;

use crate::application::ApplicationError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    code: IpcErrorCode,
    message: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum IpcErrorCode {
    InvalidProject,
    ProjectAlreadyExists,
    ProjectNotFound,
    PersistenceFailure,
    RuntimeBusy,
    ConfigurationInUse,
    ApplicationClosing,
    InvalidServiceRequest,
    UnsupportedAdapter,
    LogReadFailure,
}

impl From<crate::application::ServiceLogError> for IpcError {
    fn from(error: crate::application::ServiceLogError) -> Self {
        use crate::application::ServiceLogError;
        match error {
            ServiceLogError::Project(error) => error.into(),
            ServiceLogError::ServiceNotFound => Self {
                code: IpcErrorCode::InvalidServiceRequest,
                message: "This service is no longer registered in the selected project.",
            },
            ServiceLogError::Storage(_) => Self {
                code: IpcErrorCode::LogReadFailure,
                message: "Could not read saved service logs. Refresh logs to retry.",
            },
        }
    }
}

impl From<crate::application::RuntimeControlError> for IpcError {
    fn from(error: crate::application::RuntimeControlError) -> Self {
        use crate::application::RuntimeControlError;
        match error {
            RuntimeControlError::Project(error) => error.into(),
            RuntimeControlError::Busy => Self {
                code: IpcErrorCode::RuntimeBusy,
                message: "A project operation is already running. Refresh state before retrying.",
            },
            RuntimeControlError::ConfigurationInUse => Self {
                code: IpcErrorCode::ConfigurationInUse,
                message: "Stop all services before changing or removing this project configuration.",
            },
            RuntimeControlError::Closing => Self {
                code: IpcErrorCode::ApplicationClosing,
                message: "DevDeck is stopping managed services before closing.",
            },
            RuntimeControlError::InvalidRequest => Self {
                code: IpcErrorCode::InvalidServiceRequest,
                message: "The requested service operation is invalid. Refresh the project configuration.",
            },
            RuntimeControlError::UnsupportedAdapter => Self {
                code: IpcErrorCode::UnsupportedAdapter,
                message: "This project requires an adapter that is not available yet.",
            },
        }
    }
}

impl From<ApplicationError> for IpcError {
    fn from(error: ApplicationError) -> Self {
        match error {
            ApplicationError::Domain(_) => Self {
                code: IpcErrorCode::InvalidProject,
                message: "Project configuration is invalid.",
            },
            ApplicationError::ProjectAlreadyExists(_) => Self {
                code: IpcErrorCode::ProjectAlreadyExists,
                message: "Project already exists.",
            },
            ApplicationError::ProjectNotFound(_) => Self {
                code: IpcErrorCode::ProjectNotFound,
                message: "Project was not found.",
            },
            ApplicationError::Repository(_) => Self {
                code: IpcErrorCode::PersistenceFailure,
                message: "Project persistence failed.",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_stable_error_shape_without_internal_details() {
        let error = IpcError::from(ApplicationError::from(
            crate::domain::DomainError::EmptyProjectName,
        ));
        let value = serde_json::to_value(error).expect("IPC error should serialize");

        assert_eq!(value["code"], "invalid_project");
        assert_eq!(value["message"], "Project configuration is invalid.");

        let missing = IpcError::from(ApplicationError::ProjectNotFound("project-1".to_owned()));
        let missing = serde_json::to_value(missing).expect("IPC error should serialize");
        assert_eq!(missing["code"], "project_not_found");
        assert_eq!(missing["message"], "Project was not found.");
    }
}
