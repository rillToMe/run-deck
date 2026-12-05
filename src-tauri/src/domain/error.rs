use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    #[error(
        "Declared TCP ports must be distinct local IP addresses and nonzero ports, with at most 32 entries"
    )]
    InvalidListenPorts,
    #[error("Health-check readiness requires a configured health check")]
    MissingReadinessCheck,
    #[error("Readiness policy is invalid")]
    InvalidReadinessPolicy,
    #[error("Health check configuration is invalid")]
    InvalidHealthCheck,
    #[error("{0} must not be empty")]
    EmptyIdentifier(&'static str),
    #[error("Project name must not be empty")]
    EmptyProjectName,
    #[error("Project root directory must not be empty")]
    EmptyProjectRoot,
    #[error("Service name must not be empty")]
    EmptyServiceName,
    #[error("Executable must not be empty")]
    EmptyExecutable,
    #[error("Invalid environment variable name: {0}")]
    InvalidEnvironmentName(String),
    #[error("Duplicate service ID: {0}")]
    DuplicateServiceId(String),
    #[error("Service {service_id} depends on itself")]
    SelfDependency { service_id: String },
    #[error("Service {service_id} has duplicate dependency {dependency_id}")]
    DuplicateDependency {
        service_id: String,
        dependency_id: String,
    },
    #[error("Service {service_id} depends on unknown service {dependency_id}")]
    UnknownDependency {
        service_id: String,
        dependency_id: String,
    },
    #[error("Service dependencies contain a cycle")]
    DependencyCycle,
}
