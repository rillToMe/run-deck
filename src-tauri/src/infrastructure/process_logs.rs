use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::{
    fs::{self, OpenOptions},
    io::AsyncWriteExt,
    sync::{Mutex, watch},
};

pub use crate::application::PersistedLogEvent;
use crate::application::{ProcessOutputCapture, ProcessOutputSink};
use crate::domain::{EnvironmentValue, ProcessOutput, ProjectId, Service};

mod capture;
mod reader;
mod redaction;
mod terminal;

static NEXT_EVENT_ID: AtomicU64 = AtomicU64::new(1);
const DEFAULT_MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const DEFAULT_MAX_FILES: usize = 5;
const DEFAULT_MAX_ENTRY_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct ProcessLogStoreConfig {
    directory: PathBuf,
    max_file_bytes: u64,
    max_files: usize,
    max_entry_bytes: usize,
}

impl ProcessLogStoreConfig {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_files: DEFAULT_MAX_FILES,
            max_entry_bytes: DEFAULT_MAX_ENTRY_BYTES,
        }
    }

    pub fn with_limits(
        mut self,
        max_file_bytes: u64,
        max_files: usize,
        max_entry_bytes: usize,
    ) -> Result<Self, ProcessLogError> {
        if max_file_bytes == 0 || max_files == 0 || max_entry_bytes == 0 {
            return Err(ProcessLogError::InvalidConfiguration);
        }
        self.max_file_bytes = max_file_bytes;
        self.max_files = max_files;
        self.max_entry_bytes = max_entry_bytes;
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProcessLogError {
    #[error("Process log limits must be greater than zero")]
    InvalidConfiguration,
    #[error("Could not access process log storage: {0}")]
    Io(String),
    #[error("Could not encode process log event: {0}")]
    Serialization(String),
}

pub struct ProcessLogStore {
    config: ProcessLogStoreConfig,
    operation: Mutex<()>,
    changes: watch::Sender<u64>,
}

impl ProcessLogStore {
    pub fn new(config: ProcessLogStoreConfig) -> Self {
        Self {
            config,
            operation: Mutex::new(()),
            changes: watch::channel(0).0,
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub async fn append(
        &self,
        project_id: &ProjectId,
        service: &Service,
        output: &ProcessOutput,
    ) -> Result<PersistedLogEvent, ProcessLogError> {
        let mut text = terminal::normalize(&output.bytes);
        redaction::Redactor::default().redact(&mut text, service);
        self.append_normalized(project_id, service, output.stream, text)
            .await
    }

    async fn append_normalized(
        &self,
        project_id: &ProjectId,
        service: &Service,
        stream: crate::domain::OutputStream,
        mut text: terminal::NormalizedText,
    ) -> Result<PersistedLogEvent, ProcessLogError> {
        let _operation = self.operation.lock().await;
        if truncate_utf8(&mut text.content, self.config.max_entry_bytes) {
            text.truncated = true;
            text.styles.clear();
        }
        let timestamp_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let event_id = format!(
            "{}-{}-{}",
            timestamp_unix_ms,
            std::process::id(),
            NEXT_EVENT_ID.fetch_add(1, Ordering::Relaxed)
        );
        let mut event = PersistedLogEvent {
            event_id,
            project_id: project_id.as_str().to_owned(),
            service_id: service.id().as_str().to_owned(),
            timestamp_unix_ms,
            stream,
            stored_byte_length: text.content.len(),
            ansi_sequences_removed: text.controls_removed,
            original_byte_length: text.original_bytes,
            redacted: text.redacted,
            truncated: text.truncated,
            content: text.content,
            ansi_styles: text.styles,
        };
        let mut encoded = serde_json::to_vec(&event)
            .map_err(|error| ProcessLogError::Serialization(error.to_string()))?;
        encoded.push(b'\n');
        while encoded.len() as u64 > self.config.max_file_bytes && !event.content.is_empty() {
            let excess = (encoded.len() as u64 - self.config.max_file_bytes) as usize;
            let target = event.content.len().saturating_sub(excess.max(1));
            event.truncated = true;
            event.ansi_styles.clear();
            truncate_utf8(&mut event.content, target);
            event.stored_byte_length = event.content.len();
            encoded = serde_json::to_vec(&event)
                .map_err(|error| ProcessLogError::Serialization(error.to_string()))?;
            encoded.push(b'\n');
        }
        if encoded.len() as u64 > self.config.max_file_bytes {
            return Err(ProcessLogError::InvalidConfiguration);
        }
        let path = self.path_for(project_id, service);
        self.rotate_if_needed(&path, encoded.len() as u64).await?;
        fs::create_dir_all(&self.config.directory)
            .await
            .map_err(io_error)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .map_err(io_error)?;
        file.write_all(&encoded).await.map_err(io_error)?;
        file.flush().await.map_err(io_error)?;
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
        Ok(event)
    }

    fn path_for(&self, project_id: &ProjectId, service: &Service) -> PathBuf {
        self.config.directory.join(format!(
            "process-{:016x}.jsonl",
            storage_key(project_id.as_str(), service.id().as_str())
        ))
    }

    async fn rotate_if_needed(
        &self,
        path: &Path,
        incoming_bytes: u64,
    ) -> Result<(), ProcessLogError> {
        let current_size = match fs::metadata(path).await {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(io_error(error)),
        };
        if current_size == 0
            || current_size.saturating_add(incoming_bytes) <= self.config.max_file_bytes
        {
            return Ok(());
        }

        let oldest = rotated_path(path, self.config.max_files - 1);
        if self.config.max_files == 1 {
            remove_if_present(path).await?;
            return Ok(());
        }
        remove_if_present(&oldest).await?;
        for index in (1..self.config.max_files - 1).rev() {
            let source = rotated_path(path, index);
            let destination = rotated_path(path, index + 1);
            match fs::rename(source, destination).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        match fs::rename(path, rotated_path(path, 1)).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
        Ok(())
    }
}

impl ProcessOutputSink for ProcessLogStore {
    fn begin_capture<'a>(
        &'a self,
        project_id: &'a ProjectId,
        service: &'a Service,
    ) -> Option<Box<dyn ProcessOutputCapture + 'a>> {
        Some(Box::new(capture::LogCapture::new(
            self, project_id, service,
        )))
    }

    fn persist<'a>(
        &'a self,
        project_id: &'a ProjectId,
        service: &'a Service,
        output: &'a ProcessOutput,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.append(project_id, service, output)
                .await
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    }
}

fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path
        .file_name()
        .map(std::ffi::OsString::from)
        .unwrap_or_default();
    name.push(format!(".{index}"));
    path.with_file_name(name)
}

async fn remove_if_present(path: &Path) -> Result<(), ProcessLogError> {
    match fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

fn storage_key(project_id: &str, service_id: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in project_id.bytes().chain([0xff]).chain(service_id.bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    hash
}

fn redact_content(content: &str, service: &Service) -> String {
    let mut redacted = redact_sensitive_fields(content).0;
    for (name, value) in service.environment() {
        if !is_sensitive_name(name) {
            continue;
        }
        if let EnvironmentValue::Literal(secret) = value
            && !secret.is_empty()
        {
            for part in secret.lines().filter(|part| !part.is_empty()) {
                redacted = redacted.replace(part, "[REDACTED]");
            }
        }
    }
    redact_bearer_tokens(&redacted)
}

fn sanitize_terminal_controls(content: &str) -> (String, bool) {
    let text = terminal::normalize(content.as_bytes());
    (text.content, text.controls_removed)
}

fn redact_sensitive_fields(content: &str) -> (String, Option<redaction::Continuation>) {
    let bytes = content.as_bytes();
    let mut ranges = Vec::new();
    let mut index = 0;
    let mut continuation = None;
    while index < bytes.len() {
        if !is_key_byte(bytes[index]) || (index > 0 && is_key_byte(bytes[index - 1])) {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_key_byte(bytes[index]) {
            index += 1;
        }
        if !is_sensitive_name(&content[start..index]) {
            continue;
        }

        let mut delimiter = index;
        while delimiter < bytes.len() && bytes[delimiter].is_ascii_whitespace() {
            delimiter += 1;
        }
        if delimiter < bytes.len() && matches!(bytes[delimiter], b'"' | b'\'') {
            delimiter += 1;
            while delimiter < bytes.len() && bytes[delimiter].is_ascii_whitespace() {
                delimiter += 1;
            }
        }
        if delimiter >= bytes.len() || !matches!(bytes[delimiter], b'=' | b':') {
            continue;
        }
        let mut value_start = delimiter + 1;
        while value_start < bytes.len() && bytes[value_start].is_ascii_whitespace() {
            value_start += 1;
        }
        if value_start >= bytes.len() {
            continuation = Some(redaction::Continuation::Value);
            continue;
        }
        let quote = matches!(bytes[value_start], b'"' | b'\'').then_some(bytes[value_start]);
        if quote.is_some() {
            value_start += 1;
        }
        let mut secret_start = value_start;
        if content[start..index].eq_ignore_ascii_case("authorization")
            && bytes
                .get(secret_start..secret_start + 7)
                .is_some_and(|value| value.eq_ignore_ascii_case(b"bearer "))
        {
            secret_start += 7;
        }
        let mut value_end = secret_start;
        let mut escaped = false;
        let mut closed = false;
        while value_end < bytes.len() {
            if let Some(quote) = quote {
                if bytes[value_end] == quote && !escaped {
                    closed = true;
                    break;
                }
                escaped = bytes[value_end] == b'\\' && !escaped;
            } else if bytes[value_end].is_ascii_whitespace()
                || matches!(bytes[value_end], b',' | b';' | b'&')
                || bytes[value_end] == b'"'
            {
                break;
            }
            value_end += 1;
        }
        if let Some(quote) = quote
            && !closed
        {
            continuation = Some(redaction::Continuation::Quote(quote));
        }
        while value_end > secret_start && matches!(bytes[value_end - 1], b'\r' | b'\n') {
            value_end -= 1;
        }
        if value_end > secret_start {
            ranges.push((secret_start, value_end));
        }
    }
    (replace_ranges(content, ranges), continuation)
}

fn redact_bearer_tokens(content: &str) -> String {
    let bytes = content.as_bytes();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index + 6 < bytes.len() {
        if bytes
            .get(index..index + 6)
            .is_some_and(|value| value.eq_ignore_ascii_case(b"bearer"))
            && (index == 0 || !is_key_byte(bytes[index - 1]))
            && bytes[index + 6].is_ascii_whitespace()
        {
            let mut start = index + 6;
            while start < bytes.len() && bytes[start].is_ascii_whitespace() {
                start += 1;
            }
            let mut end = start;
            while end < bytes.len()
                && !bytes[end].is_ascii_whitespace()
                && !matches!(bytes[end], b',' | b';' | b'"' | b'\'')
            {
                end += 1;
            }
            if end > start {
                ranges.push((start, end));
            }
            index = end.max(index + 6);
        } else {
            index += 1;
        }
    }
    replace_ranges(content, ranges)
}

fn replace_ranges(content: &str, mut ranges: Vec<(usize, usize)>) -> String {
    if ranges.is_empty() {
        return content.to_owned();
    }
    ranges.sort_unstable();
    let mut result = String::with_capacity(content.len());
    let mut cursor = 0;
    for (start, end) in ranges {
        if start < cursor || end <= start {
            continue;
        }
        result.push_str(&content[cursor..start]);
        result.push_str("[REDACTED]");
        cursor = end;
    }
    result.push_str(&content[cursor..]);
    result
}

fn is_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn is_sensitive_name(name: &str) -> bool {
    let normalized = name.to_ascii_lowercase().replace(['_', '-'], "");
    [
        "password",
        "passwd",
        "token",
        "secret",
        "apikey",
        "accesskey",
        "privatekey",
        "databaseurl",
        "authorization",
        "cookie",
        "credential",
    ]
    .iter()
    .any(|marker| normalized.contains(marker))
}

fn truncate_utf8(value: &mut String, max_bytes: usize) -> bool {
    if value.len() <= max_bytes {
        return false;
    }
    let boundary = value
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= max_bytes)
        .last()
        .unwrap_or(0);
    value.truncate(boundary);
    true
}

fn io_error(error: std::io::Error) -> ProcessLogError {
    ProcessLogError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::PathBuf};

    use super::*;
    use crate::domain::{
        AdapterKind, CommandSpec, EnvironmentValue, OutputStream, SecretReference, ServiceId,
    };

    pub(super) fn test_service(environment: BTreeMap<String, EnvironmentValue>) -> Service {
        Service::new(
            ServiceId::new("api-service").expect("service ID should be valid"),
            "API service",
            AdapterKind::NativeProcess,
            CommandSpec::new("app", Vec::new()).expect("command should be valid"),
            None,
            environment,
            true,
            Vec::new(),
        )
        .expect("service should be valid")
    }

    pub(super) fn temp_directory(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("devdeck-logs-{label}-{}", std::process::id()))
    }

    pub(super) fn output(stream: OutputStream, value: &[u8]) -> ProcessOutput {
        ProcessOutput {
            stream,
            bytes: value.to_vec(),
        }
    }

    #[tokio::test]
    async fn persists_stream_metadata_and_redacts_secret_fields_and_values() {
        let directory = temp_directory("redact");
        let service = test_service(BTreeMap::from([
            (
                "API_TOKEN".to_owned(),
                EnvironmentValue::Literal("actual-token-value".to_owned()),
            ),
            (
                "DATABASE_URL".to_owned(),
                EnvironmentValue::SecretRef(
                    SecretReference::new("database").expect("reference should be valid"),
                ),
            ),
        ]));
        let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
        let project_id = ProjectId::new("project-alpha").expect("project ID should be valid");
        let event = store
            .append(
                &project_id,
                &service,
                &output(
                    OutputStream::Stderr,
                    b"\x1b[31mAPI_TOKEN=actual-token-value Authorization: Bearer abc123 database_url=postgres://user:secret@db\x1b[0m\x07",
                ),
            )
            .await
            .expect("event should persist");

        assert_eq!(event.project_id, "project-alpha");
        assert_eq!(event.service_id, "api-service");
        assert_eq!(event.stream, OutputStream::Stderr);
        assert!(event.ansi_sequences_removed);
        assert!(event.redacted);
        assert!(!event.content.contains("actual-token-value"));
        assert!(!event.content.contains("abc123"));
        assert!(!event.content.contains("postgres://user:secret@db"));
        let path = store.path_for(&project_id, &service);
        let persisted = fs::read_to_string(path)
            .await
            .expect("log should be readable");
        assert!(persisted.contains("project-alpha"));
        assert!(persisted.contains("api-service"));
        assert!(!persisted.contains("actual-token-value"));
        assert!(!persisted.contains("\u{001b}"));
        fs::remove_dir_all(directory)
            .await
            .expect("test log directory should be removed");
    }

    #[tokio::test]
    async fn rotates_files_and_enforces_retention() {
        let directory = temp_directory("rotate");
        let service = test_service(BTreeMap::new());
        let store = ProcessLogStore::new(
            ProcessLogStoreConfig::new(&directory)
                .with_limits(400, 2, 64)
                .expect("limits should be valid"),
        );
        let project_id = ProjectId::new("project-alpha").expect("project ID should be valid");
        for _ in 0..8 {
            store
                .append(
                    &project_id,
                    &service,
                    &output(OutputStream::Stdout, b"ordinary output"),
                )
                .await
                .expect("event should persist");
        }
        let active = store.path_for(&project_id, &service);
        assert!(fs::metadata(&active).await.is_ok());
        assert!(fs::metadata(rotated_path(&active, 1)).await.is_ok());
        assert!(
            !fs::try_exists(rotated_path(&active, 2))
                .await
                .expect("path check should succeed")
        );
        assert!(
            fs::metadata(&active)
                .await
                .expect("active log should exist")
                .len()
                <= 400
        );
        assert!(
            fs::metadata(rotated_path(&active, 1))
                .await
                .expect("rotated log should exist")
                .len()
                <= 400
        );
        let total_files = fs::read_dir(&directory)
            .await
            .expect("directory should be readable");
        let mut count = 0;
        let mut entries = total_files;
        while entries
            .next_entry()
            .await
            .expect("directory read should succeed")
            .is_some()
        {
            count += 1;
        }
        assert!(count <= 2);
        fs::remove_dir_all(directory)
            .await
            .expect("test log directory should be removed");
    }

    #[tokio::test]
    async fn truncates_entries_and_rejects_invalid_limits() {
        assert!(
            ProcessLogStoreConfig::new("logs")
                .with_limits(0, 1, 1)
                .is_err()
        );
        let directory = temp_directory("truncate");
        let store = ProcessLogStore::new(
            ProcessLogStoreConfig::new(&directory)
                .with_limits(1024, 1, 5)
                .expect("limits should be valid"),
        );
        let project_id = ProjectId::new("project-alpha").expect("project ID should be valid");
        let event = store
            .append(
                &project_id,
                &test_service(BTreeMap::new()),
                &output(OutputStream::Stdout, "abcde🙂".as_bytes()),
            )
            .await
            .expect("event should persist");
        assert!(event.truncated);
        assert!(event.stored_byte_length <= 5);
        fs::remove_dir_all(directory)
            .await
            .expect("test log directory should be removed");
    }
}
