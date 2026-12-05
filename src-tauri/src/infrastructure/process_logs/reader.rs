use std::io::SeekFrom;

use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
};

use super::{
    ProcessLogStore, redact_content, rotated_path, sanitize_terminal_controls, truncate_utf8,
};
use crate::{
    application::{
        MAX_LOG_CONTENT_BYTES, MAX_LOG_ENTRIES, PersistedLogEvent, ProcessLogReader,
        ServiceLogError, ServiceLogSnapshot,
    },
    domain::{ProjectId, Service},
};

const MAX_READ_BYTES: usize = 1024 * 1024;
const MAX_READ_FILES: usize = 5;

impl ProcessLogReader for ProcessLogStore {
    async fn read_recent(
        &self,
        project_id: &ProjectId,
        service: &Service,
    ) -> Result<ServiceLogSnapshot, ServiceLogError> {
        let _operation = self.operation.lock().await;
        let mut snapshot = ServiceLogSnapshot {
            version: 1,
            revision: self.changes.borrow().to_string(),
            project_id: project_id.clone(),
            service_id: service.id().clone(),
            entries: Vec::new(),
            limited: false,
            skipped_entries: 0,
        };
        match tokio::fs::metadata(&self.config.directory).await {
            Ok(metadata) if !metadata.is_dir() => {
                return Err(ServiceLogError::Storage(
                    "Log storage is not a directory".to_owned(),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(snapshot),
            Err(error) => return Err(read_error(error)),
        }
        let path = self.path_for(project_id, service);
        let mut read_budget = MAX_READ_BYTES;
        let mut content_bytes = 0;
        'files: for index in 0..self.config.max_files.min(MAX_READ_FILES) {
            let path = if index == 0 {
                path.clone()
            } else {
                rotated_path(&path, index)
            };
            let mut file = match File::open(&path).await {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(read_error(error)),
            };
            let size = file.metadata().await.map_err(read_error)?.len();
            let start = size.saturating_sub(read_budget as u64);
            file.seek(SeekFrom::Start(start))
                .await
                .map_err(read_error)?;
            let mut bytes = Vec::new();
            file.take(read_budget as u64)
                .read_to_end(&mut bytes)
                .await
                .map_err(read_error)?;
            read_budget -= bytes.len();
            let complete = if start > 0 {
                snapshot.limited = true;
                let boundary = bytes
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(bytes.len(), |index| index + 1);
                &bytes[boundary..]
            } else {
                &bytes[..]
            };
            for line in complete
                .rsplit(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
            {
                let Ok(mut event) = serde_json::from_slice::<PersistedLogEvent>(line) else {
                    snapshot.skipped_entries += 1;
                    continue;
                };
                if event.project_id != project_id.as_str()
                    || event.service_id != service.id().as_str()
                {
                    snapshot.skipped_entries += 1;
                    continue;
                }
                if snapshot.entries.len() == MAX_LOG_ENTRIES {
                    snapshot.limited = true;
                    break 'files;
                }
                let (sanitized, controls_removed) = sanitize_terminal_controls(&event.content);
                event.content = redact_content(&sanitized, service);
                event.redacted |= event.content != sanitized;
                event.ansi_sequences_removed |= controls_removed;
                event.truncated |= truncate_utf8(
                    &mut event.content,
                    self.config.max_entry_bytes.min(MAX_LOG_CONTENT_BYTES),
                );
                event.stored_byte_length = event.content.len();
                if content_bytes + event.content.len() > MAX_LOG_CONTENT_BYTES {
                    snapshot.limited = true;
                    break 'files;
                }
                content_bytes += event.content.len();
                snapshot.entries.push(event);
            }
            if read_budget == 0 {
                snapshot.limited = true;
                break;
            }
        }
        snapshot.entries.reverse();
        Ok(snapshot)
    }
}

fn read_error(error: std::io::Error) -> ServiceLogError {
    ServiceLogError::Storage(error.to_string())
}

#[cfg(test)]
mod tests;
