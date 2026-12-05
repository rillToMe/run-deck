use super::*;

#[tokio::test]
async fn stopping_selected_service_stops_dependents_and_keeps_dependencies_and_independent_running()
{
    let (orchestrator, control, _events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
            service("independent", &[], true),
        ],
        &[],
    );
    for name in ["database", "api", "web", "independent"] {
        control.release(name);
    }
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .expect("all services should start");
    let report = orchestrator
        .stop_selected(&[id("api")], TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("selected subtree should stop");
    assert_eq!(report.stopped, [id("web"), id("api")]);
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database lifecycle")
            .state()
            .await,
        ProcessState::Running
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("independent"))
            .expect("independent lifecycle")
            .state()
            .await,
        ProcessState::Running
    );
    let report = orchestrator
        .stop_selected(&[id("api")], TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("repeat stop should work");
    assert_eq!(report.already_stopped, [id("web"), id("api")]);
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("remaining services should stop");
}

#[tokio::test]
async fn selected_stop_failure_protects_target_until_dependent_cleanup_can_be_retried() {
    let (orchestrator, control, _events) = setup(
        vec![service("api", &[], true), service("web", &["api"], true)],
        &[],
    );
    for name in ["api", "web"] {
        control.release(name);
    }
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .expect("services should start");
    control.stop_failures["web"].store(1, Ordering::SeqCst);
    let error = orchestrator
        .stop_selected(&[id("api")], TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect_err("dependent cleanup should fail");
    let OrchestrationError::StopFailed { report, .. } = error else {
        panic!("expected partial shutdown");
    };
    assert_eq!(report.blocked[0].service_id, id("api"));
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("api lifecycle")
            .state()
            .await,
        ProcessState::Running
    );
    orchestrator
        .stop_selected(&[id("api")], TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("cleanup retry should work");
    assert_eq!(*control.stops.lock().await, ["web", "web", "api"]);
}
