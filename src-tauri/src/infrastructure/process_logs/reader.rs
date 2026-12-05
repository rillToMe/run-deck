use std::io::SeekFrom;

use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
};

use super::{
    ProcessLogStore, redact_content, redaction::Redactor, rotated_path, sanitize_terminal_controls,
    terminal::MAX_ENTRY_STYLES, truncate_utf8,
};
use crate::{
    application::{
        LogStyleRange, MAX_LOG_CONTENT_BYTES, MAX_LOG_ENTRIES, MAX_LOG_ENTRY_DISPLAY_BYTES,
        MAX_LOG_ENTRY_LINES, MAX_LOG_STYLE_RANGES, PersistedLogEvent, ProcessLogReader,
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
        let mut style_count = 0;
        let mut ids = std::collections::HashSet::new();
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
                    || event.event_id.is_empty()
                    || event.event_id.len() > 128
                    || !event.event_id.is_ascii()
                    || event.event_id.bytes().any(|byte| byte.is_ascii_control())
                    || !ids.insert(event.event_id.clone())
                {
                    snapshot.skipped_entries += 1;
                    continue;
                }
                if snapshot.entries.len() == MAX_LOG_ENTRIES {
                    snapshot.limited = true;
                    break 'files;
                }
                let previous = event.content.clone();
                let (sanitized, controls_removed) = sanitize_terminal_controls(&event.content);
                event.content = redact_content(&sanitized, service);
                event.redacted |= event.content != sanitized;
                event.ansi_sequences_removed |= controls_removed;
                event.truncated |= truncate_utf8(
                    &mut event.content,
                    self.config.max_entry_bytes.min(MAX_LOG_ENTRY_DISPLAY_BYTES),
                );
                if let Some((boundary, _)) = event
                    .content
                    .match_indices('\n')
                    .nth(MAX_LOG_ENTRY_LINES - 1)
                    && boundary + 1 < event.content.len()
                {
                    event.content.truncate(boundary + 1);
                    event.truncated = true;
                }
                if previous != event.content
                    || !valid_styles(&event.content, &event.ansi_styles)
                    || style_count + event.ansi_styles.len() > MAX_LOG_STYLE_RANGES
                {
                    event.ansi_styles.clear();
                }
                style_count += event.ansi_styles.len();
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
        for stream in [
            crate::domain::OutputStream::Stdout,
            crate::domain::OutputStream::Stderr,
        ] {
            let combined: String = snapshot
                .entries
                .iter()
                .filter(|entry| entry.stream == stream)
                .map(|entry| entry.content.as_str())
                .collect();
            let mut text = super::terminal::NormalizedText {
                content: combined.clone(),
                ..Default::default()
            };
            Redactor::default().redact(&mut text, service);
            if text.content != combined {
                for entry in snapshot
                    .entries
                    .iter_mut()
                    .filter(|entry| entry.stream == stream)
                {
                    entry.content =
                        "[REDACTED: sensitive output crossed saved entry boundaries]\n".to_owned();
                    entry.stored_byte_length = entry.content.len();
                    entry.redacted = true;
                    entry.ansi_styles.clear();
                }
            }
        }
        Ok(snapshot)
    }
}

fn valid_styles(content: &str, styles: &[LogStyleRange]) -> bool {
    if styles.is_empty() {
        return true;
    }
    if styles.len() > MAX_ENTRY_STYLES {
        return false;
    }
    let mut boundaries = std::collections::HashSet::new();
    let mut length = 0;
    boundaries.insert(0);
    for character in content.chars() {
        length += character.len_utf16();
        boundaries.insert(length);
    }
    let mut end = 0;
    for range in styles {
        if range.start < end
            || range.start >= range.end
            || !boundaries.contains(&range.start)
            || !boundaries.contains(&range.end)
            || range.style.foreground.is_some_and(|color| color > 15)
        {
            return false;
        }
        end = range.end;
    }
    true
}

fn read_error(error: std::io::Error) -> ServiceLogError {
    ServiceLogError::Storage(error.to_string())
}

#[cfg(test)]
mod tests;
