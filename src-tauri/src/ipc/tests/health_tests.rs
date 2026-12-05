use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn wait_health(fixture: &Fixture, expected: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = fixture
            .invoke("get_project_runtime", json!({ "projectId": "project-1" }))
            .expect("runtime snapshot");
        if snapshot["services"][0]["health"]["state"] == expected {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "health did not become {expected}: {snapshot}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn process_alive_health_round_trips_sqlite_and_notifies_without_marking_ready() {
    let fixture = Fixture::new();
    let mut value = runtime_tests::native_project();
    let check = json!({ "probe": { "type": "process_alive" }, "intervalMs": 100, "timeoutMs": 500, "retries": 0 });
    value["services"][0]["healthCheck"] = check.clone();
    fixture
        .invoke("create_project", json!({ "project": value }))
        .expect("save");
    let selected = fixture
        .invoke("select_project", json!({ "id": "project-1" }))
        .expect("load");
    assert_eq!(selected["project"]["services"][0]["healthCheck"], check);
    let initial = fixture
        .invoke("get_project_runtime", json!({ "projectId": "project-1" }))
        .expect("initial snapshot");
    assert_eq!(initial["services"][0]["health"]["state"], "unknown");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    let healthy = wait_health(&fixture, "healthy");
    assert_eq!(healthy["services"][0]["state"], "running");
    assert_eq!(healthy["services"][0]["readiness"], "not_checked");
    assert!(healthy["services"][0]["health"]["checkedAtUnixMs"].is_u64());
    assert!(
        healthy["revision"]
            .as_str()
            .expect("revision")
            .parse::<u64>()
            .expect("number")
            > initial["revision"]
                .as_str()
                .expect("revision")
                .parse::<u64>()
                .expect("number")
    );
    let stopped = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("stop");
    assert_eq!(stopped["services"][0]["health"]["state"], "unknown");
    assert_eq!(
        stopped["services"][0]["health"]["checkedAtUnixMs"],
        Value::Null
    );
}

#[test]
fn native_http_health_reports_failure_and_recovery_through_runtime_ipc() {
    let fixture = Fixture::new();
    let listener = tauri::async_runtime::block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .expect("listener");
    let port = listener.local_addr().expect("address").port();
    let available = Arc::new(AtomicBool::new(true));
    let response_state = available.clone();
    let server = tauri::async_runtime::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut headers = Vec::new();
            let mut byte = [0];
            while !headers.ends_with(b"\r\n\r\n") {
                assert_eq!(stream.read(&mut byte).await.expect("request"), 1);
                headers.push(byte[0]);
                assert!(headers.len() <= 4096);
            }
            let status = if response_state.load(Ordering::SeqCst) {
                "204 No Content"
            } else {
                "503 Unavailable"
            };
            stream
                .write_all(
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await
                .expect("response");
        }
    });
    let mut value = runtime_tests::native_project();
    value["services"][0]["healthCheck"] = json!({ "probe": { "type": "http", "host": "127.0.0.1", "port": port, "path": "/health", "https": false, "expectedStatus": 204 }, "intervalMs": 100, "timeoutMs": 1000, "retries": 1 });
    fixture
        .invoke("create_project", json!({ "project": value }))
        .expect("save");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    let healthy = wait_health(&fixture, "healthy");
    let pid = healthy["services"][0]["processId"].clone();
    available.store(false, Ordering::SeqCst);
    let failed = wait_health(&fixture, "unhealthy");
    assert_eq!(
        failed["services"][0]["health"]["issue"],
        "unexpected_http_status"
    );
    assert_eq!(failed["services"][0]["state"], "running");
    assert_eq!(failed["services"][0]["processId"], pid);
    assert!(!failed.to_string().contains("/health"));
    available.store(true, Ordering::SeqCst);
    let recovered = wait_health(&fixture, "healthy");
    assert_eq!(recovered["services"][0]["health"]["consecutiveFailures"], 0);
    assert_eq!(recovered["services"][0]["processId"], pid);
    assert_eq!(recovered["services"][0]["readiness"], "not_checked");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("stop");
    server.abort();
    tauri::async_runtime::block_on(server).expect_err("server task should be cancelled");
}

#[test]
fn invalid_health_configuration_is_rejected_without_persistence_or_secret_exposure() {
    let fixture = Fixture::new();
    for check in [
        json!({ "probe": { "type": "process_alive", "shell": "private-secret" }, "intervalMs": 100, "timeoutMs": 500, "retries": 0 }),
        json!({ "probe": { "type": "tcp", "host": "http://private-secret@host", "port": 80 }, "intervalMs": 100, "timeoutMs": 500, "retries": 0 }),
        json!({ "probe": { "type": "http", "host": "localhost", "port": 8080, "path": "/health?token=private-secret", "https": false, "expectedStatus": 200 }, "intervalMs": 100, "timeoutMs": 500, "retries": 0 }),
        json!({ "probe": { "type": "process_alive" }, "intervalMs": 0, "timeoutMs": 500, "retries": 0 }),
    ] {
        let mut value = project();
        value["services"][0]["healthCheck"] = check;
        let error = fixture
            .invoke("create_project", json!({ "project": value }))
            .expect_err("invalid health configuration");
        assert!(!error.to_string().contains("private-secret"));
    }
    assert!(fixture.events().is_empty());
    assert_eq!(
        fixture.invoke("list_projects", json!({})).expect("list"),
        json!([])
    );
}
