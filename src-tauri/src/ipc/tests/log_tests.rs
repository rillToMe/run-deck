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
