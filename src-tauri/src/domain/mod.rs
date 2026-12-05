mod adapter;
mod configuration;
mod dependency_graph;
mod error;
mod health;
mod model;
mod startup;

pub use adapter::{
    AdapterError, AdapterErrorKind, AdapterOperation, AdapterRuntime, HealthStatus, OutputStream,
    ProcessExit, ProcessIdentity, ProcessOutput, RuntimeInfo, ServiceAdapter, ServiceEndpoint,
};
pub use configuration::{CURRENT_SCHEMA_VERSION, ConfigurationError, ProjectConfiguration};
pub use dependency_graph::DependencyGraph;
pub use error::DomainError;
pub use health::{HealthCheck, HealthIssue, HealthProbe, HealthSnapshot, HealthState};
pub use model::{
    AdapterKind, CommandSpec, EnvironmentValue, ProcessState, Project, ProjectId, SecretReference,
    Service, ServiceId,
};
pub use startup::{ListenPort, ReadinessPolicy, ReadinessState};
