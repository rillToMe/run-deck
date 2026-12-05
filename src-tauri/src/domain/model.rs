use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{DependencyGraph, DomainError, HealthCheck, ListenPort, ReadinessPolicy};

macro_rules! identifier_type {
    ($type_name:ident, $label:literal) => {
        #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
        #[serde(try_from = "String", into = "String")]
        pub struct $type_name(String);

        impl $type_name {
            pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
                let value = value.into();
                if value.trim().is_empty() {
                    return Err(DomainError::EmptyIdentifier($label));
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $type_name {
            type Error = DomainError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl From<$type_name> for String {
            fn from(value: $type_name) -> Self {
                value.0
            }
        }
    };
}

identifier_type!(ProjectId, "Project ID");
identifier_type!(ServiceId, "Service ID");
identifier_type!(SecretReference, "Secret reference");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdapterKind {
    NativeProcess,
    SshTunnel,
    HttpTunnel,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "CommandSpecData", into = "CommandSpecData")]
pub struct CommandSpec {
    executable: PathBuf,
    arguments: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandSpecData {
    executable: PathBuf,
    arguments: Vec<String>,
}

impl CommandSpec {
    pub fn new(
        executable: impl Into<PathBuf>,
        arguments: Vec<String>,
    ) -> Result<Self, DomainError> {
        let executable = executable.into();
        if executable.as_os_str().is_empty() {
            return Err(DomainError::EmptyExecutable);
        }
        Ok(Self {
            executable,
            arguments,
        })
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }
}

impl TryFrom<CommandSpecData> for CommandSpec {
    type Error = DomainError;

    fn try_from(value: CommandSpecData) -> Result<Self, Self::Error> {
        Self::new(value.executable, value.arguments)
    }
}

impl From<CommandSpec> for CommandSpecData {
    fn from(value: CommandSpec) -> Self {
        Self {
            executable: value.executable,
            arguments: value.arguments,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum EnvironmentValue {
    Literal(String),
    SecretRef(SecretReference),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "ServiceData", into = "ServiceData")]
pub struct Service {
    id: ServiceId,
    name: String,
    adapter: AdapterKind,
    command: CommandSpec,
    working_directory: Option<PathBuf>,
    environment: BTreeMap<String, EnvironmentValue>,
    enabled: bool,
    dependencies: Vec<ServiceId>,
    health_check: Option<HealthCheck>,
    ports: Vec<ListenPort>,
    readiness_policy: ReadinessPolicy,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServiceData {
    id: ServiceId,
    name: String,
    adapter: AdapterKind,
    command: CommandSpec,
    #[serde(alias = "working_directory")]
    working_directory: Option<PathBuf>,
    environment: BTreeMap<String, EnvironmentValue>,
    enabled: bool,
    dependencies: Vec<ServiceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    health_check: Option<HealthCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ports: Vec<ListenPort>,
    #[serde(default, skip_serializing_if = "ReadinessPolicy::is_not_checked")]
    readiness_policy: ReadinessPolicy,
}

impl Service {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: ServiceId,
        name: impl Into<String>,
        adapter: AdapterKind,
        command: CommandSpec,
        working_directory: Option<PathBuf>,
        environment: BTreeMap<String, EnvironmentValue>,
        enabled: bool,
        dependencies: Vec<ServiceId>,
    ) -> Result<Self, DomainError> {
        let service = Self {
            id,
            name: name.into(),
            adapter,
            command,
            working_directory,
            environment,
            enabled,
            dependencies,
            health_check: None,
            ports: Vec::new(),
            readiness_policy: ReadinessPolicy::NotChecked,
        };
        service.validate()?;
        Ok(service)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.ports.len() > 32
            || self.ports.iter().any(|port| port.port == 0)
            || self
                .ports
                .iter()
                .enumerate()
                .any(|(index, port)| self.ports[..index].iter().any(|other| port.overlaps(other)))
        {
            return Err(DomainError::InvalidListenPorts);
        }
        if self.readiness_policy == ReadinessPolicy::HealthCheck && self.health_check.is_none() {
            return Err(DomainError::MissingReadinessCheck);
        }
        if let Some(check) = &self.health_check {
            check.validate()?;
        }
        if self.name.trim().is_empty() {
            return Err(DomainError::EmptyServiceName);
        }

        for name in self.environment.keys() {
            let mut characters = name.chars();
            let valid_first = characters
                .next()
                .is_some_and(|character| character == '_' || character.is_ascii_alphabetic());
            if !valid_first
                || !characters
                    .all(|character| character == '_' || character.is_ascii_alphanumeric())
            {
                return Err(DomainError::InvalidEnvironmentName(name.clone()));
            }
        }

        let mut dependencies = HashSet::new();
        for dependency in &self.dependencies {
            if dependency == &self.id {
                return Err(DomainError::SelfDependency {
                    service_id: self.id.as_str().to_owned(),
                });
            }
            if !dependencies.insert(dependency) {
                return Err(DomainError::DuplicateDependency {
                    service_id: self.id.as_str().to_owned(),
                    dependency_id: dependency.as_str().to_owned(),
                });
            }
        }

        Ok(())
    }

    pub fn id(&self) -> &ServiceId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn adapter(&self) -> &AdapterKind {
        &self.adapter
    }

    pub fn command(&self) -> &CommandSpec {
        &self.command
    }

    pub fn working_directory(&self) -> Option<&Path> {
        self.working_directory.as_deref()
    }

    pub fn environment(&self) -> &BTreeMap<String, EnvironmentValue> {
        &self.environment
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn dependencies(&self) -> &[ServiceId] {
        &self.dependencies
    }

    pub fn health_check(&self) -> Option<&HealthCheck> {
        self.health_check.as_ref()
    }

    pub fn with_health_check(mut self, check: Option<HealthCheck>) -> Result<Self, DomainError> {
        self.health_check = check;
        self.validate()?;
        Ok(self)
    }

    pub fn ports(&self) -> &[ListenPort] {
        &self.ports
    }

    pub fn readiness_policy(&self) -> ReadinessPolicy {
        self.readiness_policy
    }

    pub fn with_startup_policy(
        mut self,
        ports: Vec<ListenPort>,
        readiness: ReadinessPolicy,
    ) -> Result<Self, DomainError> {
        self.ports = ports;
        self.readiness_policy = readiness;
        self.validate()?;
        Ok(self)
    }
}

impl TryFrom<ServiceData> for Service {
    type Error = DomainError;

    fn try_from(value: ServiceData) -> Result<Self, Self::Error> {
        Self::new(
            value.id,
            value.name,
            value.adapter,
            value.command,
            value.working_directory,
            value.environment,
            value.enabled,
            value.dependencies,
        )?
        .with_health_check(value.health_check)?
        .with_startup_policy(value.ports, value.readiness_policy)
    }
}

impl From<Service> for ServiceData {
    fn from(value: Service) -> Self {
        Self {
            id: value.id,
            name: value.name,
            adapter: value.adapter,
            command: value.command,
            working_directory: value.working_directory,
            environment: value.environment,
            enabled: value.enabled,
            dependencies: value.dependencies,
            health_check: value.health_check,
            ports: value.ports,
            readiness_policy: value.readiness_policy,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "ProjectData", into = "ProjectData")]
pub struct Project {
    id: ProjectId,
    name: String,
    root_directory: PathBuf,
    services: Vec<Service>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectData {
    id: ProjectId,
    name: String,
    #[serde(alias = "root_directory")]
    root_directory: PathBuf,
    services: Vec<Service>,
}

impl Project {
    pub fn new(
        id: ProjectId,
        name: impl Into<String>,
        root_directory: impl Into<PathBuf>,
        services: Vec<Service>,
    ) -> Result<Self, DomainError> {
        let project = Self {
            id,
            name: name.into(),
            root_directory: root_directory.into(),
            services,
        };
        project.validate()?;
        Ok(project)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.name.trim().is_empty() {
            return Err(DomainError::EmptyProjectName);
        }
        if self.root_directory.as_os_str().is_empty() {
            return Err(DomainError::EmptyProjectRoot);
        }

        DependencyGraph::new(&self.services).map(|_| ())
    }

    pub fn id(&self) -> &ProjectId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn root_directory(&self) -> &Path {
        &self.root_directory
    }

    pub fn services(&self) -> &[Service] {
        &self.services
    }
}

impl TryFrom<ProjectData> for Project {
    type Error = DomainError;

    fn try_from(value: ProjectData) -> Result<Self, Self::Error> {
        Self::new(value.id, value.name, value.root_directory, value.services)
    }
}

impl From<Project> for ProjectData {
    fn from(value: Project) -> Self {
        Self {
            id: value.id,
            name: value.name,
            root_directory: value.root_directory,
            services: value.services,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProcessState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

impl ProcessState {
    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Stopped, Self::Starting)
                | (Self::Stopped, Self::Failed)
                | (Self::Starting, Self::Running)
                | (Self::Starting, Self::Stopping)
                | (Self::Starting, Self::Failed)
                | (Self::Running, Self::Stopping)
                | (Self::Running, Self::Stopped)
                | (Self::Running, Self::Failed)
                | (Self::Stopping, Self::Stopped)
                | (Self::Stopping, Self::Failed)
                | (Self::Failed, Self::Starting)
                | (Self::Failed, Self::Stopping)
                | (Self::Failed, Self::Stopped)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service_id(value: &str) -> ServiceId {
        ServiceId::new(value).expect("test service ID should be valid")
    }

    fn service(id: &str, dependencies: &[&str]) -> Service {
        Service::new(
            service_id(id),
            id,
            AdapterKind::NativeProcess,
            CommandSpec::new("node", vec!["server.js".to_owned()])
                .expect("test command should be valid"),
            None,
            BTreeMap::new(),
            true,
            dependencies.iter().map(|value| service_id(value)).collect(),
        )
        .expect("test service should be valid")
    }

    fn project(services: Vec<Service>) -> Result<Project, DomainError> {
        Project::new(
            ProjectId::new("project-1").expect("test project ID should be valid"),
            "Example",
            "C:/projects/example",
            services,
        )
    }

    #[test]
    fn rejects_empty_ids_and_commands() {
        assert_eq!(
            ProjectId::new(" "),
            Err(DomainError::EmptyIdentifier("Project ID"))
        );
        assert_eq!(
            CommandSpec::new("", vec![]),
            Err(DomainError::EmptyExecutable)
        );
    }

    #[test]
    fn validates_dependency_references_and_cycles() {
        let missing = project(vec![service("api", &["database"])])
            .expect_err("missing dependency must be rejected");
        assert!(matches!(missing, DomainError::UnknownDependency { .. }));

        let cycle = project(vec![
            service("api", &["worker"]),
            service("worker", &["api"]),
        ])
        .expect_err("dependency cycle must be rejected");
        assert_eq!(cycle, DomainError::DependencyCycle);

        assert!(
            project(vec![
                service("database", &[]),
                service("api", &["database"])
            ])
            .is_ok()
        );
    }

    #[test]
    fn validates_environment_names_and_duplicate_service_ids() {
        let environment = BTreeMap::from([(
            "INVALID-NAME".to_owned(),
            EnvironmentValue::Literal("value".to_owned()),
        )]);
        let invalid_environment = Service::new(
            service_id("api"),
            "API",
            AdapterKind::NativeProcess,
            CommandSpec::new("node", vec![]).expect("test command should be valid"),
            None,
            environment,
            true,
            vec![],
        )
        .expect_err("invalid environment name must be rejected");
        assert!(matches!(
            invalid_environment,
            DomainError::InvalidEnvironmentName(_)
        ));

        let duplicate = project(vec![service("api", &[]), service("api", &[])])
            .expect_err("duplicate service IDs must be rejected");
        assert!(matches!(duplicate, DomainError::DuplicateServiceId(_)));
    }

    #[test]
    fn process_state_allows_only_defined_transitions() {
        assert!(ProcessState::Stopped.can_transition_to(ProcessState::Starting));
        assert!(ProcessState::Stopped.can_transition_to(ProcessState::Failed));
        assert!(ProcessState::Running.can_transition_to(ProcessState::Failed));
        assert!(ProcessState::Running.can_transition_to(ProcessState::Stopped));
        assert!(!ProcessState::Stopped.can_transition_to(ProcessState::Running));
    }

    #[test]
    fn rejects_invalid_models_during_deserialization() {
        let invalid_project = serde_json::json!({
            "id": "project-1",
            "name": " ",
            "root_directory": "C:/projects/example",
            "services": []
        });

        assert!(serde_json::from_value::<Project>(invalid_project).is_err());
    }

    #[test]
    fn project_configuration_round_trips_through_serde() {
        let project = project(vec![
            service("database", &[]),
            service("api", &["database"]),
        ])
        .expect("test project should be valid");
        let encoded = serde_json::to_string(&project).expect("project should serialize");
        let decoded: Project =
            serde_json::from_str(&encoded).expect("valid project should deserialize");

        assert_eq!(decoded, project);
    }
}
