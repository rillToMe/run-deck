use std::{future::Future, time::Duration};

use serde::{Deserialize, Serialize};

use super::{AdapterKind, ListenPort, Service, ServiceId};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdapterOperation {
    Validate,
    Prepare,
    Start,
    HealthCheck,
    Stop,
    Wait,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdapterErrorKind {
    InvalidConfiguration,
    ExecutableNotFound,
    PermissionDenied,
    PortConflict,
    Timeout,
    ReadinessTimeout,
    DependencyFailed,
    Io,
    Unsupported,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, thiserror::Error)]
#[error("{operation:?} failed for service {service_id:?}: {message}")]
pub struct AdapterError {
    pub service_id: ServiceId,
    pub operation: AdapterOperation,
    pub kind: AdapterErrorKind,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<ListenPort>,
}

impl AdapterError {
    pub fn new(
        service_id: ServiceId,
        operation: AdapterOperation,
        kind: AdapterErrorKind,
        message: impl Into<String>,
        retryable: bool,
    ) -> Self {
        Self {
            service_id,
            operation,
            kind,
            message: message.into(),
            retryable,
            port: None,
        }
    }

    pub fn for_port(mut self, port: ListenPort) -> Self {
        self.port = Some(port);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServiceEndpoint {
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub instance_id: u64,
    pub process_id: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessExit {
    pub code: Option<i32>,
    pub success: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessOutput {
    pub stream: OutputStream,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeInfo {
    pub process_id: Option<u32>,
    pub process_identity: Option<ProcessIdentity>,
    pub endpoints: Vec<ServiceEndpoint>,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", content = "message", rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Unhealthy(String),
}

pub trait AdapterRuntime: Send + Sync {
    fn runtime_info(&self) -> RuntimeInfo;

    fn wait_for_exit(&self) -> impl Future<Output = Result<ProcessExit, AdapterError>> + Send + '_;

    fn next_output(&self) -> impl Future<Output = Option<ProcessOutput>> + Send + '_ {
        async { None }
    }

    fn dropped_output_bytes(&self) -> u64 {
        0
    }

    fn total_output_bytes(&self) -> u64 {
        0
    }
}

pub trait ServiceAdapter: Send + Sync {
    type Prepared: Send;
    type Runtime: AdapterRuntime + 'static;

    fn kind(&self) -> AdapterKind;

    fn validate<'a>(
        &'a self,
        service: &'a Service,
    ) -> impl Future<Output = Result<(), AdapterError>> + Send + 'a;

    fn prepare<'a>(
        &'a self,
        service: &'a Service,
    ) -> impl Future<Output = Result<Self::Prepared, AdapterError>> + Send + 'a;

    fn start(
        &self,
        prepared: Self::Prepared,
    ) -> impl Future<Output = Result<Self::Runtime, AdapterError>> + Send;

    fn health_check<'a>(
        &'a self,
        runtime: &'a Self::Runtime,
    ) -> impl Future<Output = Result<Option<HealthStatus>, AdapterError>> + Send + 'a;

    fn stop<'a>(
        &'a self,
        runtime: &'a Self::Runtime,
        timeout: Duration,
    ) -> impl Future<Output = Result<(), AdapterError>> + Send + 'a;
}
