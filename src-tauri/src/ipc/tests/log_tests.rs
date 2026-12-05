use super::*;
use crate::{
    application::ProjectRepository,
    domain::{OutputStream, ProcessOutput, ProjectId},
    infrastructure::{ProcessLogStore, ProcessLogStoreConfig},
};
use tauri::Manager;

#[test]
fn log_commands_read_only_registered_services_and_keep_storage_errors_private() {
    let directory = std::env::temp_dir().join(format!("devdeck-log-ipc-{}", std::process::id()));
    let logs = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let fixture = Fixture::with_logs(logs.clone());
    fixture
        .invoke("create_project", json!({ "project": project() }))
        .expect("create project");
    let id = ProjectId::new("project-1").expect("valid ID");
    tauri::async_runtime::block_on(async {
        let stored = fixture
            ._app
            .state::<SqliteProjectRepository>()
            .find(&id)
            .await
            .expect("repository")
            .expect("project");
        logs.append(
            &id,
            &stored.services()[0],
            &ProcessOutput {
                stream: OutputStream::Stderr,
                bytes: b"token=private-value error\n".to_vec(),
            },
        )
        .await
        .expect("append");
    });
    let response = fixture
        .invoke(
            "get_service_logs",
            json!({ "projectId": "project-1", "serviceId": "api" }),
        )
        .expect("logs should load");
    assert_eq!(response["entries"][0]["stream"], "stderr");
    assert_eq!(
        response["entries"][0]["content"],
        "token=[REDACTED] error\n"
    );
    assert!(!response.to_string().contains("private-value"));
    assert_eq!(
        fixture
            .invoke(
                "get_service_logs",
                json!({ "projectId": "project-1", "serviceId": "missing" })
            )
            .expect_err("unknown service")["code"],
        "invalid_service_request"
    );
    assert_eq!(
        fixture
            .invoke(
                "get_service_logs",
                json!({ "projectId": "missing", "serviceId": "api" })
            )
            .expect_err("unknown project")["code"],
        "project_not_found"
    );
    tauri::async_runtime::block_on(async {
        tokio::fs::remove_dir_all(&directory)
            .await
            .expect("cleanup");
        tokio::fs::write(&directory, b"not a log directory")
            .await
            .expect("create invalid storage");
    });
    let error = fixture
        .invoke(
            "get_service_logs",
            json!({ "projectId": "project-1", "serviceId": "api" }),
        )
        .expect_err("storage should fail");
    assert_eq!(error["code"], "log_read_failure");
    assert!(
        !error
            .to_string()
            .contains(&directory.to_string_lossy().to_string())
    );
    tauri::async_runtime::block_on(tokio::fs::remove_file(directory)).expect("cleanup file");
}

#[test]
fn persisted_native_output_triggers_bounded_metadata_notifications_and_can_be_read() {
    let directory = std::env::temp_dir().join(format!("devdeck-log-bridge-{}", std::process::id()));
    let logs = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let fixture = Fixture::with_logs(logs.clone());
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>()
        .inner()
        .clone();
    let tasks = super::super::runtime::RuntimeTasks::start(
        fixture._app.handle().clone(),
        &controller,
        &logs,
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    fixture
        ._app
        .listen_any(super::super::runtime::LOGS_CHANGED_EVENT, move |event| {
            sender
                .send(event.payload().to_owned())
                .expect("event receiver");
        });
    fixture
        .invoke(
            "create_project",
            json!({ "project": super::runtime_tests::native_project() }),
        )
        .expect("create project");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    let payload: Value = serde_json::from_str(
        &receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("log notification"),
    )
    .expect("JSON");
    assert_eq!(payload.as_object().expect("object").len(), 2);
    assert_eq!(payload["version"], 1);
    assert!(
        payload["revision"]
            .as_str()
            .expect("revision")
            .parse::<u64>()
            .is_ok()
    );
    let response = fixture
        .invoke(
            "get_service_logs",
            json!({ "projectId": "project-1", "serviceId": "api" }),
        )
        .expect("read native logs");
    assert!(!response["entries"].as_array().expect("entries").is_empty());
    tauri::async_runtime::block_on(async {
        assert!(controller.shutdown().await);
        tasks.stop_observer().await;
        tokio::fs::remove_dir_all(directory).await.expect("cleanup");
    });
}

#[test]
fn native_split_ansi_and_credentials_are_normalized_and_eof_output_is_persisted() {
    let directory =
        std::env::temp_dir().join(format!("devdeck-native-normalized-{}", std::process::id()));
    let logs = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let fixture = Fixture::with_logs(logs);
    let mut project = super::runtime_tests::native_project();
    project["services"][0]["environment"]["DEVDECK_PROCESS_TEST_OUTPUT"] =
        json!({ "type": "literal", "value": "ansi-split" });
    fixture
        .invoke("create_project", json!({ "project": project }))
        .expect("create project");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let response = fixture
                    .invoke(
                        "get_service_logs",
                        json!({ "projectId": "project-1", "serviceId": "api" }),
                    )
                    .expect("read");
                if response.to_string().contains("plain stderr") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("native output should arrive");
    });
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("stop");
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>()
        .inner()
        .clone();
    tauri::async_runtime::block_on(async {
        assert!(controller.shutdown().await);
    });
    let response = fixture
        .invoke(
            "get_service_logs",
            json!({ "projectId": "project-1", "serviceId": "api" }),
        )
        .expect("read final output");
    let serialized = response.to_string();
    assert!(serialized.contains("native styled"));
    assert!(serialized.contains("ansiStyles"));
    assert!(serialized.contains("last partial"));
    assert!(!serialized.contains("private-native-value"));
    assert!(!serialized.contains("private-clipboard"));
    assert!(!serialized.contains("\\u001b"));
    tauri::async_runtime::block_on(tokio::fs::remove_dir_all(directory)).expect("cleanup");
}

#[test]
fn large_native_output_drains_with_bounded_saved_and_displayed_content() {
    let directory = std::env::temp_dir().join(format!(
        "devdeck-native-log-pressure-{}",
        std::process::id()
    ));
    let logs = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let fixture = Fixture::with_logs(logs.clone());
    let mut project = super::runtime_tests::native_project();
    project["services"][0]["environment"]["DEVDECK_PROCESS_TEST_OUTPUT"] =
        json!({ "type": "literal", "value": "large" });
    project["services"][0]["environment"]["DEVDECK_PROCESS_TEST_HOLD_MS"] =
        json!({ "type": "literal", "value": "50" });
    fixture
        .invoke("create_project", json!({ "project": project }))
        .expect("create project");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>()
        .inner()
        .clone();
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let response = fixture
                    .invoke("get_project_runtime", json!({ "projectId": "project-1" }))
                    .expect("state");
                if response["services"][0]["state"] == "stopped" {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("large output must not block process exit");
        assert!(controller.shutdown().await);
    });
    let response = fixture
        .invoke(
            "get_service_logs",
            json!({ "projectId": "project-1", "serviceId": "api" }),
        )
        .expect("read bounded logs");
    let entries = response["entries"].as_array().expect("entries");
    assert!(entries.len() <= crate::application::MAX_LOG_ENTRIES);
    assert!(entries.iter().any(|entry| entry["truncated"] == true));
    assert!(
        entries
            .iter()
            .map(|entry| entry["content"].as_str().expect("text").len())
            .sum::<usize>()
            <= crate::application::MAX_LOG_CONTENT_BYTES
    );
    assert!(
        entries
            .iter()
            .all(|entry| entry["content"].as_str().expect("text").len()
                <= crate::application::MAX_LOG_ENTRY_DISPLAY_BYTES)
    );
    tauri::async_runtime::block_on(tokio::fs::remove_dir_all(directory)).expect("cleanup");
}
