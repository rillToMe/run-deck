use std::collections::BTreeMap;

use super::*;
use crate::{
    domain::OutputStream,
    infrastructure::process_logs::{
        ProcessLogStoreConfig,
        tests::{output, temp_directory, test_service},
    },
};

#[tokio::test]
async fn reads_retained_files_in_append_order_and_returns_empty_for_missing_logs() {
    let directory = temp_directory("read-rotation");
    let store = ProcessLogStore::new(
        ProcessLogStoreConfig::new(&directory)
            .with_limits(500, 3, 100)
            .expect("valid limits"),
    );
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    assert!(
        store
            .read_recent(&id, &service)
            .await
            .expect("missing logs are empty")
            .entries
            .is_empty()
    );
    for index in 0..6 {
        store
            .append(
                &id,
                &service,
                &output(OutputStream::Stdout, format!("entry {index}\n").as_bytes()),
            )
            .await
            .expect("append should succeed");
    }
    let snapshot = store
        .read_recent(&id, &service)
        .await
        .expect("rotated logs should load");
    let content: Vec<_> = snapshot
        .entries
        .iter()
        .map(|event| event.content.as_str())
        .collect();
    assert_eq!(content, ["entry 3\n", "entry 4\n", "entry 5\n"]);
    assert_eq!(snapshot.revision, "6");
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn bounds_entry_count_and_content_bytes_and_keeps_latest_entries() {
    let directory = temp_directory("read-limits");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    for _ in 0..MAX_LOG_ENTRIES + 5 {
        store
            .append(&id, &service, &output(OutputStream::Stdout, b"small\n"))
            .await
            .expect("append");
    }
    let small = store.read_recent(&id, &service).await.expect("read");
    assert_eq!(small.entries.len(), MAX_LOG_ENTRIES);
    assert!(small.limited);
    let mut latest = String::new();
    for _ in 0..12 {
        latest = store
            .append(
                &id,
                &service,
                &output(OutputStream::Stderr, &vec![b'x'; 64 * 1024]),
            )
            .await
            .expect("append")
            .event_id;
    }
    let large = store.read_recent(&id, &service).await.expect("read");
    assert!(large.limited);
    assert!(
        large
            .entries
            .iter()
            .map(|event| event.content.len())
            .sum::<usize>()
            <= MAX_LOG_CONTENT_BYTES
    );
    assert_eq!(large.entries.last().expect("latest entry").event_id, latest);
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn skips_corrupt_or_wrong_service_entries_and_sanitizes_saved_content() {
    let directory = temp_directory("read-untrusted");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    let mut event = store
        .append(&id, &service, &output(OutputStream::Stderr, b"safe"))
        .await
        .expect("append");
    event.content = "\x1b]52;c;payload\x07<script>text</script> password=private-value".to_owned();
    let mut bytes = serde_json::to_vec(&event).expect("encode");
    bytes.extend_from_slice(b"\ninvalid JSON\n");
    event.service_id = "another-service".to_owned();
    bytes.extend_from_slice(&serde_json::to_vec(&event).expect("encode"));
    bytes.push(b'\n');
    let path = store.path_for(&id, &service);
    tokio::fs::write(&path, &bytes)
        .await
        .expect("write test log");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    assert_eq!(snapshot.skipped_entries, 2);
    assert_eq!(snapshot.entries.len(), 1);
    let content = &snapshot.entries[0].content;
    assert!(content.contains("<script>text</script>"));
    assert!(!content.contains("private-value"));
    assert!(!content.contains("payload"));
    assert!(snapshot.entries[0].redacted);
    assert_eq!(tokio::fs::read(&path).await.expect("read file"), bytes);
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn oversized_or_partial_file_does_not_expand_the_read_budget() {
    let directory = temp_directory("read-oversized");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    let event = store
        .append(
            &id,
            &service,
            &output(OutputStream::Stdout, b"last complete event"),
        )
        .await
        .expect("append");
    let mut bytes = vec![b'x'; MAX_READ_BYTES + 100];
    bytes.push(b'\n');
    bytes.extend_from_slice(&serde_json::to_vec(&event).expect("encode"));
    bytes.extend_from_slice(b"\n{partial");
    tokio::fs::write(store.path_for(&id, &service), bytes)
        .await
        .expect("write test file");
    let snapshot = store
        .read_recent(&id, &service)
        .await
        .expect("bounded read");
    assert!(snapshot.limited);
    assert_eq!(snapshot.skipped_entries, 1);
    assert_eq!(snapshot.entries, [event]);
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn untrusted_styles_and_extreme_lines_fall_back_to_bounded_plain_text() {
    let directory = temp_directory("read-style-limits");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    let mut event = store
        .append(&id, &service, &output(OutputStream::Stdout, b"safe"))
        .await
        .expect("append");
    event.content = "🙂text".to_owned();
    event.ansi_styles = vec![crate::application::LogStyleRange {
        start: 1,
        end: 4,
        style: crate::application::LogStyle {
            foreground: Some(255),
            bold: false,
            underline: false,
        },
    }];
    let path = store.path_for(&id, &service);
    tokio::fs::write(&path, serde_json::to_vec(&event).expect("JSON"))
        .await
        .expect("write");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    assert_eq!(snapshot.entries[0].content, "🙂text");
    assert!(snapshot.entries[0].ansi_styles.is_empty());
    event.content = "x\n".repeat(300);
    event.ansi_styles.clear();
    tokio::fs::write(&path, serde_json::to_vec(&event).expect("JSON"))
        .await
        .expect("write");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    assert!(snapshot.entries[0].truncated);
    assert_eq!(
        snapshot.entries[0].content.matches('\n').count(),
        MAX_LOG_ENTRY_LINES
    );
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn legacy_sensitive_values_split_between_entries_are_never_sent_to_the_viewer() {
    let directory = temp_directory("read-legacy-secret");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let id = ProjectId::new("project-alpha").expect("valid project");
    let service = test_service(BTreeMap::new());
    store
        .append(&id, &service, &output(OutputStream::Stdout, b"API_TO"))
        .await
        .expect("first");
    store
        .append(
            &id,
            &service,
            &output(OutputStream::Stdout, b"KEN=legacy-secret\n"),
        )
        .await
        .expect("second");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    assert_eq!(snapshot.entries.len(), 2);
    assert!(snapshot.entries.iter().all(|entry| entry.redacted));
    assert!(
        !serde_json::to_string(&snapshot)
            .expect("JSON")
            .contains("legacy-secret")
    );
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}
