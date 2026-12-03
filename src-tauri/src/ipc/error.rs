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
