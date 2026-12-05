use super::*;
use tauri::Manager;

#[test]
fn busy_port_reports_configured_address_without_spawning_and_retry_works_after_release() {
    let fixture = Fixture::new();
    let listener = tauri::async_runtime::block_on(tokio::net::TcpListener::bind("0.0.0.0:0"))
        .expect("existing listener");
    let port = listener.local_addr().expect("address").port();
    let mut value = runtime_tests::native_project();
    value["services"][0]["ports"] = json!([{ "host": "127.0.0.1", "port": port }]);
    value["services"][0]["readinessPolicy"] = json!("process_running");
    fixture
        .invoke("create_project", json!({ "project": value }))
        .expect("save");
    let selected = fixture
        .invoke("select_project", json!({ "id": "project-1" }))
        .expect("load");
    assert_eq!(
        selected["project"]["services"][0]["ports"],
        value["services"][0]["ports"]
    );
    assert_eq!(
        selected["project"]["services"][0]["readinessPolicy"],
        "process_running"
    );
    let failed = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("authoritative failure");
    assert_eq!(failed["lastResult"]["outcome"], "failed");
    assert_eq!(failed["services"][0]["state"], "failed");
    assert_eq!(failed["services"][0]["processId"], Value::Null);
    assert_eq!(failed["services"][0]["lastError"]["code"], "port_conflict");
    assert_eq!(
        failed["services"][0]["portConflict"],
        json!({ "host": "127.0.0.1", "port": port })
    );
    assert!(!failed.to_string().contains("Could not bind"));
    drop(listener);
    let retry = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("retry");
    assert_eq!(retry["services"][0]["state"], "running");
    assert_eq!(retry["services"][0]["readiness"], "ready");
    assert_eq!(retry["services"][0]["portConflict"], Value::Null);
    fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("stop");
}

#[test]
fn explicit_health_readiness_persists_and_resets_after_stop() {
    let fixture = Fixture::new();
    let mut value = runtime_tests::native_project();
    value["services"][0]["healthCheck"] = json!({ "probe": { "type": "process_alive" }, "intervalMs": 100, "timeoutMs": 500, "retries": 0 });
    value["services"][0]["readinessPolicy"] = json!("health_check");
    fixture
        .invoke("create_project", json!({ "project": value }))
        .expect("save");
    let initial = fixture
        .invoke("get_project_runtime", json!({ "projectId": "project-1" }))
        .expect("initial");
    assert_eq!(initial["services"][0]["readiness"], "not_ready");
    let ready = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "run_all" }),
        )
        .expect("start");
    assert_eq!(ready["lastResult"]["outcome"], "succeeded");
    assert_eq!(ready["services"][0]["state"], "running");
    assert_eq!(ready["services"][0]["readiness"], "ready");
    assert_eq!(ready["services"][0]["health"]["state"], "healthy");
    let stopped = fixture
        .invoke(
            "control_project",
            json!({ "projectId": "project-1", "action": "stop_all" }),
        )
        .expect("stop");
    assert_eq!(stopped["services"][0]["readiness"], "not_ready");
    let selected = fixture
        .invoke("select_project", json!({ "id": "project-1" }))
        .expect("round trip");
    assert_eq!(
        selected["project"]["services"][0]["readinessPolicy"],
        "health_check"
    );
}

#[test]
fn invalid_ports_and_readiness_policies_fail_before_persistence() {
    let fixture = Fixture::new();
    for patch in [
        json!({ "ports": [{ "host": "private-host", "port": 8080 }] }),
        json!({ "ports": [{ "host": "127.0.0.1", "port": 0 }] }),
        json!({ "ports": [{ "host": "127.0.0.1", "port": 8080, "shell": "private-secret" }] }),
        json!({ "ports": [{ "host": "127.0.0.1", "port": 8080 }, { "host": "0.0.0.0", "port": 8080 }] }),
        json!({ "readinessPolicy": "health_check" }),
        json!({ "readinessPolicy": "private-policy" }),
    ] {
        let mut value = runtime_tests::native_project();
        value["services"][0]
            .as_object_mut()
            .expect("service")
            .extend(patch.as_object().expect("patch").clone());
        let error = fixture
            .invoke("create_project", json!({ "project": value }))
            .expect_err("invalid startup policy");
        assert!(!error.to_string().contains("private-"));
    }
    assert!(fixture.events().is_empty());
    assert_eq!(
        fixture.invoke("list_projects", json!({})).expect("list"),
        json!([])
    );
    let controller = fixture
        ._app
        .state::<Arc<super::super::runtime::DesktopRuntime>>();
    assert!(tauri::async_runtime::block_on(controller.shutdown()));
}
