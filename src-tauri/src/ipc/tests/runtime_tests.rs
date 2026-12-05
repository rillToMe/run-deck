use super::*;
use tauri::Manager;

pub(super) fn native_project() -> Value {
    let mut value = project();
    value["services"][0]["command"] = json!({
        "executable": std::env::current_exe().expect("test executable should exist"),
        "arguments": ["--ignored", "--exact", "infrastructure::native_process::tests::child_process_helper", "--nocapture"]
    });
    value["services"][0]["environment"] = json!({
        "DEVDECK_PROCESS_TEST_CHILD": { "type": "literal", "value": "1" },
        "DEVDECK_PROCESS_TEST_HOLD": { "type": "literal", "value": "1" }
    });
    value
}

#[test]
fn native_ipc_controls_use_one_runtime_and_guard_configuration_until_stopped() {
    let fixture = Fixture::new();
    let value = native_project();
    fixture
        .invoke("create_project", json!({ "project": value }))
        .expect("create should succeed");
    let status = fixture
        .invoke("get_project_runtime", json!({ "projectId": "project-1" }))
        .expect("status should load");
    assert_eq!(status["services"][0]["state"], "stopped");
    assert_eq!(status["services"][0]["readiness"], "not_checked");
    let started = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "start", "serviceId": "api" }),
        )
        .expect("start should complete");
    assert_eq!(started["lastResult"]["outcome"], "succeeded");
    assert_eq!(started["services"][0]["state"], "running");
    let pid = started["services"][0]["processId"]
        .as_u64()
        .expect("native PID should exist");
    let reused = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("run all should reuse");
    assert_eq!(reused["services"][0]["processId"], pid);
    assert_eq!(
        fixture
            .invoke("update_project", json!({ "project": value }))
            .expect_err("running configuration should be protected")["code"],
        "configuration_in_use"
    );
    assert_eq!(
        fixture
            .invoke("remove_project", json!({ "id": "project-1" }))
            .expect_err("managed project should be protected")["code"],
        "configuration_in_use"
    );
    let restarted = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "restart", "serviceId": "api" }),
        )
        .expect("restart should complete");
    assert_eq!(restarted["lastResult"]["outcome"], "succeeded");
    assert_ne!(restarted["services"][0]["processId"], pid);
    let stopped = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop", "serviceId": "api" }),
        )
        .expect("stop should complete");
    assert_eq!(stopped["services"][0]["state"], "stopped");
    assert_eq!(stopped["services"][0]["processId"], Value::Null);
    assert_eq!(stopped["canEditConfiguration"], true);
    fixture
        .invoke("update_project", json!({ "project": value }))
        .expect("stopped configuration may change");
    fixture
        .invoke("remove_project", json!({ "id": "project-1" }))
        .expect("stopped project may be removed");
}

#[test]
fn invalid_runtime_requests_never_execute_and_errors_do_not_reveal_configuration() {
    let fixture = Fixture::new();
    fixture
        .invoke("create_project", json!({ "project": project() }))
        .expect("create should succeed");
    for request in [
        json!({ "projectId": "project-1", "action": "start" }),
        json!({ "projectId": "project-1", "action": "stop", "serviceId": "missing" }),
        json!({ "projectId": "project-1", "action": "run_all", "serviceId": "api" }),
    ] {
        assert_eq!(
            fixture
                .invoke("control_project", request)
                .expect_err("invalid request should fail")["code"],
            "invalid_service_request"
        );
    }
    assert_eq!(
        fixture
            .invoke("get_project_runtime", json!({ "projectId": "missing" }))
            .expect_err("missing project should fail")["code"],
        "project_not_found"
    );
    let result = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "start", "serviceId": "api" }),
        )
        .expect("execution failure should return authoritative result");
    assert_eq!(result["lastResult"]["outcome"], "failed");
    assert_eq!(result["services"][0]["state"], "failed");
    assert!(!result.to_string().contains("vault/private-api"));
    let stopped = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("failed startup cleanup should work");
    assert_eq!(stopped["services"][0]["state"], "stopped");
}

#[test]
fn runtime_notifies_crash_and_shutdown_cleans_native_services_across_projects() {
    let fixture = Fixture::new();
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>()
        .inner()
        .clone();
    let mut changes = controller.subscribe();
    let first = native_project();
    let mut second = native_project();
    second["id"] = json!("project-2");
    second["services"][0]["environment"]["DEVDECK_PROCESS_TEST_HOLD_MS"] =
        json!({ "type": "literal", "value": "150" });
    for value in [first, second] {
        let id = value["id"].clone();
        fixture
            .invoke("create_project", json!({ "project": value }))
            .expect("project should save");
        fixture
            .invoke(
                "control_project",
                json!({ "projectId": id, "action": "run_all" }),
            )
            .expect("run all should complete");
    }
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                changes
                    .changed()
                    .await
                    .expect("notifications should remain open");
                let id = crate::domain::ProjectId::new("project-2").expect("valid project ID");
                let status = controller
                    .status(fixture._app.state::<SqliteProjectRepository>().inner(), id)
                    .await
                    .expect("status should load");
                if status.services[0].state == crate::domain::ProcessState::Stopped {
                    break;
                }
            }
        })
        .await
        .expect("native exit should notify state");
        assert!(controller.shutdown().await);
        let status = controller
            .status(
                fixture._app.state::<SqliteProjectRepository>().inner(),
                crate::domain::ProjectId::new("project-1").expect("valid ID"),
            )
            .await
            .expect("status should load");
        assert_eq!(
            status.services[0].state,
            crate::domain::ProcessState::Stopped
        );
        assert!(!status.can_run_all);
    });
}

#[test]
fn runtime_bridge_emits_only_version_and_revision_and_joins_its_observer() {
    let fixture = Fixture::new();
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>()
        .inner()
        .clone();
    let tasks = super::super::runtime::RuntimeTasks::start(
        fixture._app.handle().clone(),
        &controller,
        fixture
            ._app
            .state::<Arc<crate::infrastructure::ProcessLogStore>>()
            .inner(),
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    fixture
        ._app
        .listen_any(super::super::runtime::RUNTIME_CHANGED_EVENT, move |event| {
            sender
                .send(event.payload().to_owned())
                .expect("test event receiver should stay open");
        });
    fixture
        .invoke("create_project", json!({ "project": native_project() }))
        .expect("project should save");
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("startup should complete");
    let payload: Value = serde_json::from_str(
        &receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("runtime bridge should publish state"),
    )
    .expect("notification should be JSON");
    assert_eq!(
        payload
            .as_object()
            .expect("event should be an object")
            .len(),
        2
    );
    assert_eq!(payload["version"], 1);
    assert!(
        payload["revision"]
            .as_str()
            .expect("revision should be a string")
            .parse::<u64>()
            .is_ok()
    );
    tauri::async_runtime::block_on(async {
        assert!(controller.shutdown().await);
        tasks.stop_observer().await;
    });
}
