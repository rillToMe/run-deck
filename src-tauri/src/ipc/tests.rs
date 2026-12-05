use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tauri::{
    Listener,
    ipc::{CallbackFn, InvokeBody},
    test::{MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets},
    webview::InvokeRequest,
};

use super::project_events::PROJECT_CHANGED_EVENT;
use crate::infrastructure::SqliteProjectRepository;

mod health_tests;
mod log_tests;
mod runtime_tests;
mod startup_tests;

struct Fixture {
    _app: tauri::App<MockRuntime>,
    pool: sqlx::SqlitePool,
    webview: tauri::WebviewWindow<MockRuntime>,
    events: Arc<Mutex<Vec<Value>>>,
}

impl Fixture {
    fn new() -> Self {
        Self::build(
            Arc::new(crate::infrastructure::ProcessLogStore::new(
                crate::infrastructure::ProcessLogStoreConfig::new(
                    std::env::temp_dir().join("devdeck-unused-ipc-logs"),
                ),
            )),
            Arc::new(TestOutputSink),
        )
    }

    fn with_logs(logs: Arc<crate::infrastructure::ProcessLogStore>) -> Self {
        Self::build(logs.clone(), logs)
    }

    fn build(
        logs: Arc<crate::infrastructure::ProcessLogStore>,
        output_sink: Arc<dyn crate::application::ProcessOutputSink>,
    ) -> Self {
        let pool = tauri::async_runtime::block_on(async {
            sqlx::sqlite::SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("test database should open")
        });
        let repository =
            tauri::async_runtime::block_on(SqliteProjectRepository::from_pool(pool.clone()))
                .expect("test migration should apply");
        let app = mock_builder()
            .manage(repository)
            .manage(logs.clone())
            .manage(Arc::new(super::runtime::DesktopRuntime::new(
                |_| crate::infrastructure::NativeProcessAdapter,
                output_sink,
                super::runtime::desktop_options().expect("desktop options should be valid"),
                std::time::Duration::from_secs(5),
            )))
            .invoke_handler(tauri::generate_handler![
                super::validate_project,
                super::create_project,
                super::update_project,
                super::list_projects,
                super::select_project,
                super::remove_project,
                super::runtime::get_project_runtime,
                super::runtime::control_project,
                super::logs::get_service_logs,
            ])
            .build(mock_context(noop_assets()))
            .expect("mock app should build");
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        app.listen_any(PROJECT_CHANGED_EVENT, move |event| {
            captured.lock().expect("events lock should succeed").push(
                serde_json::from_str(event.payload()).expect("project event should contain JSON"),
            );
        });
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("mock webview should build");
        Self {
            _app: app,
            pool,
            webview,
            events,
        }
    }

    fn invoke(&self, command: &str, body: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.webview,
            InvokeRequest {
                cmd: command.to_owned(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .expect("test URL should parse"),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.to_owned(),
            },
        )
        .map(|response| {
            response
                .deserialize()
                .expect("response should contain JSON")
        })
    }

    fn events(&self) -> Vec<Value> {
        self.events
            .lock()
            .expect("events lock should succeed")
            .clone()
    }
}

struct TestOutputSink;

impl crate::application::ProcessOutputSink for TestOutputSink {
    fn persist<'a>(
        &'a self,
        _: &'a crate::domain::ProjectId,
        _: &'a crate::domain::Service,
        _: &'a crate::domain::ProcessOutput,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

fn project() -> Value {
    json!({
        "id": "project-1", "name": "Example", "rootDirectory": "C:/projects/example",
        "services": [{
            "id": "api", "name": "API", "adapter": "native_process",
            "command": { "executable": "node", "arguments": ["server.js", "literal;echo nothing"] },
            "workingDirectory": null, "enabled": true, "dependencies": [],
            "environment": { "API_TOKEN": { "type": "secret_ref", "value": "vault/private-api" } }
        }]
    })
}

#[test]
fn project_commands_publish_metadata_after_successful_persistence() {
    let fixture = Fixture::new();
    let original = project();
    let summary = fixture
        .invoke("create_project", json!({ "project": original }))
        .expect("create should succeed");
    assert_eq!(
        summary,
        json!({ "id": "project-1", "name": "Example", "serviceCount": 1 })
    );
    assert_eq!(
        fixture.events(),
        vec![json!({ "version": 1, "projectId": "project-1", "kind": "created" })]
    );
    let selected = fixture
        .invoke("select_project", json!({ "id": "project-1" }))
        .expect("created project should be readable");
    assert_eq!(
        selected["project"]["services"][0]["environment"],
        original["services"][0]["environment"]
    );

    let mut updated = original;
    updated["name"] = json!("Renamed");
    fixture
        .invoke("update_project", json!({ "project": updated }))
        .expect("update should succeed");
    let selected = fixture
        .invoke("select_project", json!({ "id": "project-1" }))
        .expect("updated project should be readable");
    assert_eq!(selected["project"]["name"], "Renamed");
    fixture
        .invoke("remove_project", json!({ "id": "project-1" }))
        .expect("remove should succeed");
    assert_eq!(
        fixture
            .invoke("list_projects", json!({}))
            .expect("list should succeed"),
        json!([])
    );
    assert_eq!(
        fixture.events(),
        vec![
            json!({ "version": 1, "projectId": "project-1", "kind": "created" }),
            json!({ "version": 1, "projectId": "project-1", "kind": "updated" }),
            json!({ "version": 1, "projectId": "project-1", "kind": "removed" }),
        ]
    );
    assert!(
        !serde_json::to_string(&fixture.events())
            .expect("events should serialize")
            .contains("vault/private-api")
    );
}

#[test]
fn rejected_mutations_and_read_commands_do_not_publish_changes() {
    let fixture = Fixture::new();
    fixture
        .invoke("validate_project", json!({ "project": project() }))
        .expect("validation should succeed");
    fixture
        .invoke("list_projects", json!({}))
        .expect("list should succeed");
    assert_eq!(
        fixture
            .invoke("update_project", json!({ "project": project() }))
            .expect_err("missing update should fail")["code"],
        "project_not_found"
    );
    assert_eq!(
        fixture
            .invoke("remove_project", json!({ "id": "project-1" }))
            .expect_err("missing removal should fail")["code"],
        "project_not_found"
    );
    let mut invalid = project();
    invalid["name"] = json!("");
    assert_eq!(
        fixture
            .invoke("create_project", json!({ "project": invalid }))
            .expect_err("invalid create should fail")["code"],
        "invalid_project"
    );
    assert!(fixture.events().is_empty());
    fixture
        .invoke("create_project", json!({ "project": project() }))
        .expect("create should succeed");
    assert_eq!(
        fixture
            .invoke("create_project", json!({ "project": project() }))
            .expect_err("duplicate should fail")["code"],
        "project_already_exists"
    );
    assert_eq!(fixture.events().len(), 1);
}

#[test]
fn persistence_failure_does_not_publish_a_project_change() {
    let fixture = Fixture::new();
    tauri::async_runtime::block_on(fixture.pool.close());
    let error = fixture
        .invoke("create_project", json!({ "project": project() }))
        .expect_err("closed storage should reject writes");
    assert_eq!(
        error,
        json!({ "code": "persistence_failure", "message": "Project persistence failed." })
    );
    assert!(fixture.events().is_empty());
}

#[test]
fn unknown_configuration_fields_are_rejected_before_persistence_or_notification() {
    let fixture = Fixture::new();
    let mut invalid = project();
    invalid["services"][0]["unknownSecurityField"] = json!("private-value");
    let error = fixture
        .invoke("create_project", json!({ "project": invalid }))
        .expect_err("unknown input field should fail");
    assert!(!error.to_string().contains("private-value"));
    assert!(fixture.events().is_empty());
}
