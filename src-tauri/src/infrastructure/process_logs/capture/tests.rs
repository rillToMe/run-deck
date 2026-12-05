use std::collections::BTreeMap;

use super::*;
use crate::{
    application::ProcessLogReader,
    infrastructure::process_logs::{
        ProcessLogStoreConfig,
        tests::{output, temp_directory, test_service},
    },
};

fn collect(parts: &[&[u8]]) -> Vec<NormalizedText> {
    let service = test_service(BTreeMap::new());
    let mut stream = StreamNormalizer::default();
    let mut entries = Vec::new();
    for part in parts {
        entries.extend(stream.push(part, &service));
    }
    entries.extend(stream.finish(&service));
    entries
}

#[test]
fn utf8_and_safe_sgr_survive_every_possible_chunk_boundary() {
    let source = "\x1b[31;1m🙂 merah\x1b[0m normal\n".as_bytes();
    for split in 0..=source.len() {
        let entries = collect(&[&source[..split], &source[split..]]);
        let content: String = entries.iter().map(|entry| entry.content.as_str()).collect();
        assert_eq!(content, "🙂 merah normal\n", "split {split}");
        assert!(
            entries
                .iter()
                .flat_map(|entry| &entry.styles)
                .any(|range| range.start == 0
                    && range.end == 8
                    && range.style.foreground == Some(1)
                    && range.style.bold)
        );
    }
}

#[test]
fn terminal_commands_and_bidi_controls_never_become_display_actions() {
    let source = "before\x1b]52;c;clipboard-secret\x07\x1b]8;;https://evil.invalid\x1b\\label\x1b]8;;\x1b\\\x1bPprivate-dcs\x1b\\\u{009d}9;private-osc\u{009c}\x1b[2J\x1b[8mvisible\x1b[0m\u{202e}עברית فارسی\u{200c}\x08\x00\rnext\r\n".as_bytes();
    let parts: Vec<_> = source.chunks(1).collect();
    let entries = collect(&parts);
    let content: String = entries.iter().map(|entry| entry.content.as_str()).collect();
    assert_eq!(content, "beforelabelvisibleעברית فارسی\u{200c}\nnext\n");
    assert!(!content.contains("private"));
    assert!(!content.contains("clipboard-secret"));
    assert!(!content.contains("evil.invalid"));
}

#[test]
fn credentials_and_multiline_private_keys_are_redacted_before_any_entry_is_emitted() {
    let source = b"API_TOKEN=top-secret\nAuthorization: Bearer abc123\npassword=\"escaped\\\"secret\"\nTOKEN=\nnext-line-secret\nBearer\nnext-bearer-secret\nsecret=\"first\nsecond-secret\"\n-----BEGIN OPENSSH PRIVATE KEY-----\nprivate-body\n-----END OPENSSH PRIVATE KEY-----\nsafe\n";
    let parts: Vec<_> = source.chunks(1).collect();
    let entries = collect(&parts);
    let content: String = entries.iter().map(|entry| entry.content.as_str()).collect();
    for secret in [
        "top-secret",
        "abc123",
        "escaped",
        "next-line-secret",
        "next-bearer-secret",
        "first",
        "second-secret",
        "private-body",
        "PRIVATE KEY",
    ] {
        assert!(!content.contains(secret), "leaked {secret}: {content}");
    }
    assert!(content.ends_with("safe\n"));
    assert!(entries.iter().any(|entry| entry.redacted));
}

#[test]
fn oversized_lines_and_style_floods_keep_bounded_state_and_visible_plain_text() {
    let service = test_service(BTreeMap::new());
    let mut stream = StreamNormalizer::default();
    for _ in 0..32 {
        assert!(stream.push(&[b'x'; 4096], &service).is_empty());
        assert!(stream.line.content.len() <= MAX_NORMALIZED_BYTES);
    }
    let entries = stream.push(b"\nsafe\n", &service);
    assert!(entries[0].truncated);
    assert!(!entries[0].content.contains("xxxxx"));
    assert!(entries[0].content.ends_with("safe\n"));
    let flood = "\x1b[31ma\x1b[32mb".repeat(1000) + "\n";
    let normalized = collect(&[flood.as_bytes()]);
    assert_eq!(normalized[0].content.len(), 2001);
    assert!(normalized[0].styles.is_empty());
    let many_lines = collect(&[&[b'\n'; MAX_NORMALIZED_BYTES]]);
    assert_eq!(
        many_lines
            .iter()
            .map(|entry| entry.content.len())
            .sum::<usize>(),
        MAX_NORMALIZED_BYTES
    );
    assert!(
        many_lines
            .iter()
            .all(|entry| entry.content.len() <= MAX_NORMALIZED_BYTES)
    );
    let unfinished = b"safe\x1b]52;c;never-terminated";
    assert_eq!(collect(&[unfinished])[0].content, "safe");
}

#[tokio::test]
async fn capture_separates_stream_and_process_state_and_flushes_eof() {
    let directory = temp_directory("capture-streams");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let service = test_service(BTreeMap::new());
    let id = ProjectId::new("project-alpha").expect("valid project");
    let mut first = LogCapture::new(&store, &id, &service);
    first
        .persist(&output(OutputStream::Stdout, b"\x1b[31mred\n"))
        .await
        .expect("stdout");
    first
        .persist(&output(OutputStream::Stderr, b"plain error\n"))
        .await
        .expect("stderr");
    first
        .persist(&output(OutputStream::Stdout, b"last partial"))
        .await
        .expect("partial");
    first.finish().await.expect("EOF");
    let mut second = LogCapture::new(&store, &id, &service);
    second
        .persist(&output(OutputStream::Stdout, b"new process\n"))
        .await
        .expect("new process");
    second.finish().await.expect("EOF");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    assert_eq!(snapshot.entries.len(), 4);
    assert_eq!(snapshot.entries[0].ansi_styles[0].style.foreground, Some(1));
    assert!(snapshot.entries[1].ansi_styles.is_empty());
    assert_eq!(snapshot.entries[2].content, "last partial");
    assert!(snapshot.entries[3].ansi_styles.is_empty());
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}

#[tokio::test]
async fn dropped_bytes_discard_incomplete_lines_and_emit_a_safe_loss_notice() {
    let directory = temp_directory("capture-gap");
    let store = ProcessLogStore::new(ProcessLogStoreConfig::new(&directory));
    let service = test_service(BTreeMap::new());
    let id = ProjectId::new("project-alpha").expect("valid project");
    let mut capture = LogCapture::new(&store, &id, &service);
    capture
        .persist(&output(OutputStream::Stdout, b"token=partial"))
        .await
        .expect("partial");
    capture.output_lost(11);
    capture
        .persist(&output(
            OutputStream::Stdout,
            b"secret-tail\nsafe after gap\n",
        ))
        .await
        .expect("after gap");
    capture.finish().await.expect("finish");
    let snapshot = store.read_recent(&id, &service).await.expect("read");
    let content: String = snapshot
        .entries
        .iter()
        .map(|entry| entry.content.as_str())
        .collect();
    assert!(content.contains("11 bytes dropped"));
    assert!(content.contains("safe after gap"));
    assert!(!content.contains("partial"));
    assert!(!content.contains("secret-tail"));
    tokio::fs::remove_dir_all(directory).await.expect("cleanup");
}
