use std::path::PathBuf;

use serde::Deserialize;
use thiserror::Error;

use crate::domain::{
    AdapterKind, CommandSpec, DomainError, EnvironmentValue, Project, ProjectConfiguration,
    ProjectId, Service, ServiceId,
};

#[derive(Debug, Error)]
pub enum ApplicationError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("Project already exists: {0}")]
    ProjectAlreadyExists(String),
    #[error("Project not found: {0}")]
    ProjectNotFound(String),
    #[error(transparent)]
    Repository(#[from] anyhow::Error),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectDraft {
    id: String,
    name: String,
    root_directory: PathBuf,
    services: Vec<ServiceDraft>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServiceDraft {
    id: String,
    name: String,
    adapter: AdapterKind,
    command: CommandDraft,
    working_directory: Option<PathBuf>,
    environment: std::collections::BTreeMap<String, EnvironmentValue>,
    enabled: bool,
    dependencies: Vec<String>,
    #[serde(default)]
    health_check: Option<crate::domain::HealthCheck>,
    #[serde(default)]
    ports: Vec<crate::domain::ListenPort>,
    #[serde(default)]
    readiness_policy: crate::domain::ReadinessPolicy,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandDraft {
    executable: PathBuf,
    arguments: Vec<String>,
}

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    id: String,
    name: String,
    service_count: usize,
}

impl ProjectDraft {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn into_project(self) -> Result<Project, DomainError> {
        Project::new(
            ProjectId::new(self.id)?,
            self.name,
            self.root_directory,
            self.services
                .into_iter()
                .map(|service| {
                    Service::new(
                        ServiceId::new(service.id)?,
                        service.name,
                        service.adapter,
                        CommandSpec::new(service.command.executable, service.command.arguments)?,
                        service.working_directory,
                        service.environment,
                        service.enabled,
                        service
                            .dependencies
                            .into_iter()
                            .map(ServiceId::new)
                            .collect::<Result<Vec<_>, _>>()?,
                    )?
                    .with_health_check(service.health_check)?
                    .with_startup_policy(service.ports, service.readiness_policy)
                })
                .collect::<Result<Vec<_>, DomainError>>()?,
        )
    }
}

impl ProjectSummary {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn service_count(&self) -> usize {
        self.service_count
    }

    fn from_project(project: &Project) -> Self {
        Self {
            id: project.id().as_str().to_owned(),
            name: project.name().to_owned(),
            service_count: project.services().len(),
        }
    }
}

pub fn validate_project(draft: ProjectDraft) -> Result<ProjectSummary, ApplicationError> {
    let project = draft.into_project()?;

    Ok(ProjectSummary::from_project(&project))
}

pub async fn create_project<R: super::ProjectRepository>(
    repository: &R,
    draft: ProjectDraft,
) -> Result<ProjectSummary, ApplicationError> {
    let project = draft.into_project()?;
    let project_id = project.id().as_str().to_owned();
    if !repository.create(&project).await? {
        return Err(ApplicationError::ProjectAlreadyExists(project_id));
    }

    Ok(ProjectSummary::from_project(&project))
}

pub async fn update_project<R: super::ProjectRepository>(
    repository: &R,
    draft: ProjectDraft,
) -> Result<ProjectSummary, ApplicationError> {
    let project = draft.into_project()?;
    let project_id = project.id().as_str().to_owned();
    if !repository.update(&project).await? {
        return Err(ApplicationError::ProjectNotFound(project_id));
    }

    Ok(ProjectSummary::from_project(&project))
}

pub async fn list_projects<R: super::ProjectRepository>(
    repository: &R,
) -> Result<Vec<ProjectSummary>, ApplicationError> {
    Ok(repository
        .list()
        .await?
        .iter()
        .map(ProjectSummary::from_project)
        .collect())
}

pub async fn select_project<R: super::ProjectRepository>(
    repository: &R,
    id: String,
) -> Result<ProjectConfiguration, ApplicationError> {
    let project_id = ProjectId::new(id)?;
    let id = project_id.as_str().to_owned();
    let project = repository
        .find(&project_id)
        .await?
        .ok_or(ApplicationError::ProjectNotFound(id))?;

    Ok(ProjectConfiguration::new(project))
}

pub async fn remove_project<R: super::ProjectRepository>(
    repository: &R,
    id: String,
) -> Result<(), ApplicationError> {
    let project_id = ProjectId::new(id)?;
    let id = project_id.as_str().to_owned();
    if !repository.delete(&project_id).await? {
        return Err(ApplicationError::ProjectNotFound(id));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: &str, dependencies: &[&str]) -> ServiceDraft {
        ServiceDraft {
            health_check: None,
            ports: Vec::new(),
            readiness_policy: crate::domain::ReadinessPolicy::NotChecked,
            id: id.to_owned(),
            name: id.to_owned(),
            adapter: AdapterKind::NativeProcess,
            command: CommandDraft {
                executable: "node".into(),
                arguments: vec!["server.js".to_owned()],
            },
            working_directory: None,
            environment: std::collections::BTreeMap::new(),
            enabled: true,
            dependencies: dependencies
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn project(services: Vec<ServiceDraft>) -> ProjectDraft {
        ProjectDraft {
            id: "project-1".to_owned(),
            name: "Example".to_owned(),
            root_directory: "C:/projects/example".into(),
            services,
        }
    }

    #[test]
    fn validates_project_and_returns_summary_without_configuration_values() {
        let mut api = service("api", &["database"]);
        api.environment.insert(
            "TOKEN".to_owned(),
            EnvironmentValue::Literal("private-token".to_owned()),
        );
        let summary = validate_project(project(vec![service("database", &[]), api]))
            .expect("valid project should pass");

        assert_eq!(summary.id, "project-1");
        assert_eq!(summary.name, "Example");
        assert_eq!(summary.service_count, 2);
        assert!(
            !serde_json::to_string(&summary)
                .expect("summary should serialize")
                .contains("private-token")
        );
    }

    #[test]
    fn rejects_invalid_project_dependencies() {
        let error = validate_project(project(vec![service("api", &["missing"])]))
            .expect_err("unknown dependencies must be rejected");

        assert!(matches!(
            error,
            ApplicationError::Domain(DomainError::UnknownDependency { .. })
        ));
    }

    #[test]
    fn request_contract_accepts_camel_case_and_rejects_unknown_fields() {
        let request = serde_json::json!({
            "id": "project-1",
            "name": "Example",
            "rootDirectory": "C:/projects/example",
            "services": [{
                "id": "api",
                "name": "API",
                "adapter": "native_process",
                "command": {
                    "executable": "node",
                    "arguments": ["server.js"]
                },
                "workingDirectory": null,
                "environment": {},
                "enabled": true,
                "dependencies": []
            }]
        });
        let draft = serde_json::from_value::<ProjectDraft>(request.clone())
            .expect("typed IPC request should deserialize");

        assert_eq!(validate_project(draft).unwrap().service_count, 1);

        let mut request_with_unknown_field = request;
        request_with_unknown_field["unexpected"] = serde_json::json!(true);
        assert!(serde_json::from_value::<ProjectDraft>(request_with_unknown_field).is_err());
    }
}
