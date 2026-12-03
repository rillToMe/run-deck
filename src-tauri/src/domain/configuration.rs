use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{DomainError, Project};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigurationError {
    #[error("Unsupported configuration schema version: {0}")]
    UnsupportedSchemaVersion(u32),
    #[error("Invalid project configuration: {0}")]
    InvalidProject(#[from] DomainError),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    try_from = "ProjectConfigurationData",
    into = "ProjectConfigurationData"
)]
pub struct ProjectConfiguration {
    schema_version: u32,
    project: Project,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectConfigurationData {
    #[serde(rename = "schema_version")]
    schema_version: u32,
    project: Project,
}

impl ProjectConfiguration {
    pub fn new(project: Project) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            project,
        }
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn into_project(self) -> Project {
        self.project
    }

    pub fn validate(&self) -> Result<(), ConfigurationError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ConfigurationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        self.project.validate().map_err(Into::into)
    }
}

impl TryFrom<ProjectConfigurationData> for ProjectConfiguration {
    type Error = ConfigurationError;

    fn try_from(value: ProjectConfigurationData) -> Result<Self, Self::Error> {
        let configuration = Self {
            schema_version: value.schema_version,
            project: value.project,
        };
        configuration.validate()?;
        Ok(configuration)
    }
}

impl From<ProjectConfiguration> for ProjectConfigurationData {
    fn from(value: ProjectConfiguration) -> Self {
        Self {
            schema_version: value.schema_version,
            project: value.project,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::{AdapterKind, CommandSpec, Service, ServiceId};

    fn project() -> Project {
        let service = Service::new(
            ServiceId::new("api").expect("service ID should be valid"),
            "API",
            AdapterKind::NativeProcess,
            CommandSpec::new("node", vec!["server.js".to_owned()])
                .expect("command should be valid"),
            None,
            BTreeMap::new(),
            true,
            vec![],
        )
        .expect("service should be valid");

        Project::new(
            crate::domain::ProjectId::new("project-1").expect("project ID should be valid"),
            "Example",
            "C:/projects/example",
            vec![service],
        )
        .expect("project should be valid")
    }

    #[test]
    fn wraps_project_in_current_schema_version() {
        let configuration = ProjectConfiguration::new(project());

        assert_eq!(configuration.schema_version(), CURRENT_SCHEMA_VERSION);
        assert!(configuration.validate().is_ok());
    }

    #[test]
    fn rejects_unsupported_versions_and_unknown_fields() {
        let unsupported = serde_json::json!({
            "schema_version": 2,
            "project": serde_json::to_value(project()).expect("project should serialize")
        });
        assert!(matches!(
            serde_json::from_value::<ProjectConfiguration>(unsupported),
            Err(error) if error.to_string().contains("Unsupported configuration schema version")
        ));

        let mut unknown = serde_json::json!({
            "schema_version": 1,
            "project": serde_json::to_value(project()).expect("project should serialize")
        });
        unknown["unexpected"] = serde_json::json!(true);
        assert!(serde_json::from_value::<ProjectConfiguration>(unknown).is_err());
    }

    #[test]
    fn accepts_legacy_snake_case_project_fields() {
        let legacy = serde_json::json!({
            "schema_version": 1,
            "project": {
                "id": "project-1",
                "name": "Example",
                "root_directory": "C:/projects/example",
                "services": [{
                    "id": "api",
                    "name": "API",
                    "adapter": "native_process",
                    "command": {
                        "executable": "node",
                        "arguments": []
                    },
                    "working_directory": "C:/projects/example",
                    "environment": {},
                    "enabled": true,
                    "dependencies": []
                }]
            }
        });

        let configuration = serde_json::from_value::<ProjectConfiguration>(legacy)
            .expect("legacy configuration should deserialize");
        assert_eq!(
            configuration.project().services()[0]
                .working_directory()
                .expect("working directory should be present"),
            std::path::Path::new("C:/projects/example")
        );
    }
}
