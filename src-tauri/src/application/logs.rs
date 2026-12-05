use std::future::Future;

use serde::{Deserialize, Serialize};

use super::{ApplicationError, ProjectRepository};
use crate::domain::{OutputStream, ProjectId, Service, ServiceId};

pub const MAX_LOG_ENTRIES: usize = 500;
pub const MAX_LOG_CONTENT_BYTES: usize = 512 * 1024;
pub const MAX_LOG_ENTRY_DISPLAY_BYTES: usize = 16 * 1024;
pub const MAX_LOG_ENTRY_LINES: usize = 256;
pub const MAX_LOG_STYLE_RANGES: usize = 1024;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogStyle {
    pub foreground: Option<u8>,
    pub bold: bool,
    pub underline: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogStyleRange {
    pub start: usize,
    pub end: usize,
    pub style: LogStyle,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PersistedLogEvent {
    pub event_id: String,
    pub project_id: String,
    pub service_id: String,
    pub timestamp_unix_ms: u64,
    pub stream: OutputStream,
    pub content: String,
    pub ansi_sequences_removed: bool,
    pub original_byte_length: u64,
    pub stored_byte_length: usize,
    pub redacted: bool,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ansi_styles: Vec<LogStyleRange>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogSnapshot {
    pub version: u8,
    pub revision: String,
    pub project_id: ProjectId,
    pub service_id: ServiceId,
    pub entries: Vec<PersistedLogEvent>,
    pub limited: bool,
    pub skipped_entries: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceLogError {
    #[error(transparent)]
    Project(#[from] ApplicationError),
    #[error("The requested service is not registered in this project")]
    ServiceNotFound,
    #[error("Could not read process log storage: {0}")]
    Storage(String),
}

pub trait ProcessLogReader: Send + Sync {
    fn read_recent(
        &self,
        project_id: &ProjectId,
        service: &Service,
    ) -> impl Future<Output = Result<ServiceLogSnapshot, ServiceLogError>> + Send;
}

pub async fn get_service_logs<R: ProjectRepository, L: ProcessLogReader>(
    repository: &R,
    logs: &L,
    project_id: ProjectId,
    service_id: ServiceId,
) -> Result<ServiceLogSnapshot, ServiceLogError> {
    let project = repository
        .find(&project_id)
        .await
        .map_err(ApplicationError::from)?
        .ok_or_else(|| ApplicationError::ProjectNotFound(project_id.as_str().to_owned()))?;
    let service = project
        .services()
        .iter()
        .find(|service| service.id() == &service_id)
        .ok_or(ServiceLogError::ServiceNotFound)?;
    logs.read_recent(&project_id, service).await
}
