use super::*;

fn release_starts(control: &TestControl) {
    for gate in control.gates.values() {
        gate.add_permits(16);
    }
}

fn exit(control: &TestControl, service: &str, success: bool) {
    control.exits[service].send_replace(Some(ProcessExit {
        code: Some(if success { 0 } else { 17 }),
        success,
    }));
}

pub(super) async fn wait_for_state<A: ServiceAdapter + 'static>(
    orchestrator: &ProjectOrchestrator<A>,
    service: &str,
    expected: ProcessState,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while orchestrator.lifecycle(&id(service)).unwrap().state().await != expected {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("service should reach expected state");
}

async fn no_restart(events: &mut mpsc::UnboundedReceiver<String>) {
    assert!(
        tokio::time::timeout(Duration::from_millis(1100), events.recv())
            .await
            .is_err()
    );
}

async fn enable_on_failure(orchestrator: &ProjectOrchestrator<TestAdapter>, services: &[&str]) {
    for service in services {
        orchestrator
            .set_restart_policy(&id(service), RestartPolicy::OnFailure)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn dependency_failure_stops_transitive_dependents_in_reverse_order_and_keeps_independent_running()
 {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
            service("independent", &[], true),
        ],
        &[],
    );
    release_starts(&control);
    let report = orchestrator
        .run_all(options(3), &CancellationToken::new())
        .await
        .unwrap();
    for _ in 0..4 {
        next_event(&mut events).await;
    }
    let independent = orchestrator
        .lifecycle(&id("independent"))
        .unwrap()
        .process_identity()
        .await;
    exit(&control, "database", false);
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    wait_for_state(&orchestrator, "web", ProcessState::Failed).await;
    assert_eq!(*control.stops.lock().await, ["web", "api"]);
    for name in ["api", "web"] {
        let recovery = orchestrator.recovery_status(&id(name)).await.unwrap();
        assert_eq!(recovery.blocked_by, Some(id("database")));
        assert_eq!(recovery.policy, RestartPolicy::Manual);
        assert_eq!(recovery.restart_attempts, 0);
        let error = orchestrator
            .lifecycle(&id(name))
            .unwrap()
            .last_error()
            .await
            .unwrap();
        assert_eq!(error.kind, AdapterErrorKind::DependencyFailed);
        assert!(error.message.contains("database"));
    }
    assert_eq!(report.services.len(), 4);
    assert_eq!(
        orchestrator
            .lifecycle(&id("independent"))
            .unwrap()
            .state()
            .await,
        ProcessState::Running
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("independent"))
            .unwrap()
            .process_identity()
            .await,
        independent
    );
    no_restart(&mut events).await;
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn startup_failure_marks_transitive_dependents_with_original_dependency_cause() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
        ],
        &["database"],
    );
    release_starts(&control);
    let error = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(error, OrchestrationError::StartupFailed { .. }));
    assert_eq!(next_event(&mut events).await, "database");
    assert!(events.try_recv().is_err());
    for name in ["api", "web"] {
        assert_eq!(
            orchestrator.lifecycle(&id(name)).unwrap().state().await,
            ProcessState::Failed
        );
        assert_eq!(
            orchestrator
                .recovery_status(&id(name))
                .await
                .unwrap()
                .blocked_by,
            Some(id("database"))
        );
        assert_eq!(
            orchestrator
                .lifecycle(&id(name))
                .unwrap()
                .last_error()
                .await
                .unwrap()
                .kind,
            AdapterErrorKind::DependencyFailed
        );
    }
    assert!(control.stops.lock().await.is_empty());
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn on_failure_budget_survives_running_and_resets_only_on_manual_start() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    release_starts(&control);
    enable_on_failure(&orchestrator, &["api"]).await;
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(next_event(&mut events).await, "api");
    let mut previous = orchestrator
        .lifecycle(&id("api"))
        .unwrap()
        .process_identity()
        .await;
    for attempt in 1..=3 {
        exit(&control, "api", false);
        assert_eq!(next_event(&mut events).await, "api");
        wait_for_state(&orchestrator, "api", ProcessState::Running).await;
        let current = orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .process_identity()
            .await;
        assert_ne!(previous, current);
        previous = current;
        assert_eq!(
            orchestrator
                .recovery_status(&id("api"))
                .await
                .unwrap()
                .restart_attempts,
            attempt
        );
    }
    exit(&control, "api", false);
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    no_restart(&mut events).await;
    orchestrator
        .set_restart_policy(&id("api"), RestartPolicy::Manual)
        .await
        .unwrap();
    orchestrator
        .set_restart_policy(&id("api"), RestartPolicy::OnFailure)
        .await
        .unwrap();
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        3
    );
    let report = orchestrator
        .start_selected(&[id("api")], options(1), &CancellationToken::new())
        .await
        .unwrap();
    assert!(!report.services[0].already_running);
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    exit(&control, "api", false);
    assert_eq!(next_event(&mut events).await, "api");
    wait_for_state(&orchestrator, "api", ProcessState::Running).await;
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        1
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn automatic_dependency_recovery_leaves_dependents_blocked_until_manual_start() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
        ],
        &[],
    );
    release_starts(&control);
    enable_on_failure(&orchestrator, &["database", "api", "web"]).await;
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    for _ in 0..3 {
        next_event(&mut events).await;
    }
    exit(&control, "database", false);
    assert_eq!(next_event(&mut events).await, "database");
    wait_for_state(&orchestrator, "database", ProcessState::Running).await;
    for name in ["api", "web"] {
        assert_eq!(
            orchestrator.lifecycle(&id(name)).unwrap().state().await,
            ProcessState::Failed
        );
        let recovery = orchestrator.recovery_status(&id(name)).await.unwrap();
        assert_eq!(recovery.blocked_by, Some(id("database")));
        assert_eq!(recovery.restart_attempts, 0);
    }
    let report = orchestrator
        .start_selected(&[id("web")], options(2), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reported_ids(&report), ["database", "api", "web"]);
    assert!(report.services[0].already_running);
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(next_event(&mut events).await, "web");
    for name in ["api", "web"] {
        assert_eq!(
            orchestrator
                .recovery_status(&id(name))
                .await
                .unwrap()
                .blocked_by,
            None
        );
    }
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn normal_exit_propagates_unavailability_without_automatic_restart() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    release_starts(&control);
    enable_on_failure(&orchestrator, &["database", "api"]).await;
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    next_event(&mut events).await;
    exit(&control, "database", true);
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .unwrap()
            .state()
            .await,
        ProcessState::Stopped
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("database"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    no_restart(&mut events).await;
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn explicit_stop_and_policy_disable_cancel_pending_restart() {
    for disable in [false, true] {
        let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
        release_starts(&control);
        enable_on_failure(&orchestrator, &["api"]).await;
        orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await
            .unwrap();
        next_event(&mut events).await;
        exit(&control, "api", false);
        wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
        if disable {
            orchestrator
                .set_restart_policy(&id("api"), RestartPolicy::Manual)
                .await
                .unwrap();
        } else {
            orchestrator
                .lifecycle(&id("api"))
                .unwrap()
                .stop(TEST_TIMEOUT)
                .await
                .unwrap();
        }
        no_restart(&mut events).await;
        assert_eq!(
            orchestrator
                .recovery_status(&id("api"))
                .await
                .unwrap()
                .restart_attempts,
            0
        );
        orchestrator.shutdown_supervision().await.unwrap();
    }
}

#[tokio::test]
async fn cancelled_start_does_not_trigger_on_failure_restart() {
    let (orchestrator, _, mut events) = setup(vec![service("api", &[], true)], &[]);
    enable_on_failure(&orchestrator, &["api"]).await;
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(1), &task_cancellation)
            .await
    });
    next_event(&mut events).await;
    cancellation.cancel();
    assert!(task.await.unwrap().is_err());
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Stopped
    );
    no_restart(&mut events).await;
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn manual_restart_replaces_only_selected_process_and_stops_its_dependents() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
        ],
        &[],
    );
    release_starts(&control);
    let before = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    for _ in 0..3 {
        next_event(&mut events).await;
    }
    let report = orchestrator
        .restart_selected(&[id("api")], options(2), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reported_ids(&report), ["database", "api"]);
    assert!(report.services[0].already_running);
    assert_eq!(
        report.services[0].process_identity,
        before.services[0].process_identity
    );
    assert_ne!(
        report.services[1].process_identity,
        before.services[1].process_identity
    );
    assert_eq!(*control.stops.lock().await, ["web", "api"]);
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(
        orchestrator.lifecycle(&id("web")).unwrap().state().await,
        ProcessState::Failed
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("web"))
            .await
            .unwrap()
            .blocked_by,
        Some(id("api"))
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn manually_restarting_dependency_and_dependents_clears_blocking_and_preserves_policy() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
        ],
        &[],
    );
    release_starts(&control);
    enable_on_failure(&orchestrator, &["web"]).await;
    let before = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    for _ in 0..3 {
        next_event(&mut events).await;
    }
    let report = orchestrator
        .restart_selected(
            &[id("database"), id("api"), id("web")],
            options(2),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    for (before, after) in before.services.iter().zip(&report.services) {
        assert_ne!(before.process_identity, after.process_identity);
        assert_eq!(
            orchestrator
                .recovery_status(&after.service_id)
                .await
                .unwrap()
                .blocked_by,
            None
        );
    }
    for _ in 0..3 {
        next_event(&mut events).await;
    }
    exit(&control, "web", false);
    assert_eq!(next_event(&mut events).await, "web");
    wait_for_state(&orchestrator, "web", ProcessState::Running).await;
    assert_eq!(
        orchestrator
            .recovery_status(&id("web"))
            .await
            .unwrap()
            .restart_attempts,
        1
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn cleanup_failure_prevents_manual_process_replacement_and_preserves_cause() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    release_starts(&control);
    let before = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    next_event(&mut events).await;
    control.stop_failures["api"].store(1, Ordering::SeqCst);
    let error = orchestrator
        .restart_selected(&[id("database")], options(2), &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(error, OrchestrationError::RestartFailed { failures, .. }
        if matches!(&failures[..], [ServiceStopFailure { service_id, source: LifecycleError::Adapter(error) }]
            if service_id == &id("api") && error.message == "Test cleanup failed"))
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .unwrap()
            .process_identity()
            .await,
        Some(before.services[0].process_identity.clone())
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .unwrap()
            .state()
            .await,
        ProcessState::Running
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .last_error()
            .await
            .unwrap()
            .kind,
        AdapterErrorKind::Io
    );
    assert!(events.try_recv().is_err());
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn successful_cleanup_retry_clears_previous_propagation_errors() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    release_starts(&control);
    enable_on_failure(&orchestrator, &["database"]).await;
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    next_event(&mut events).await;
    control.stop_failures["api"].store(1, Ordering::SeqCst);
    exit(&control, "database", false);
    assert_eq!(next_event(&mut events).await, "database");
    wait_for_state(&orchestrator, "database", ProcessState::Running).await;
    let recovery = orchestrator.recovery_status(&id("database")).await.unwrap();
    assert!(recovery.propagation_errors.is_empty());
    assert_eq!(recovery.last_error, None);
    assert_eq!(recovery.restart_attempts, 1);
    assert_eq!(*control.stops.lock().await, ["api", "api", "database"]);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn automatic_restart_retries_cleanup_before_spawning_a_replacement() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    release_starts(&control);
    enable_on_failure(&orchestrator, &["api"]).await;
    let before = orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    control.stop_failures["api"].store(1, Ordering::SeqCst);
    exit(&control, "api", false);
    assert_eq!(next_event(&mut events).await, "api");
    wait_for_state(&orchestrator, "api", ProcessState::Running).await;
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        2
    );
    assert_eq!(*control.stops.lock().await, ["api", "api"]);
    assert_ne!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .process_identity()
            .await,
        Some(before.services[0].process_identity.clone())
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn failed_dependent_cleanup_exhausts_bounded_retries_without_restarting_root() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    release_starts(&control);
    enable_on_failure(&orchestrator, &["database", "api"]).await;
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    next_event(&mut events).await;
    control.stop_failures["api"].store(16, Ordering::SeqCst);
    exit(&control, "database", false);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let recovery = orchestrator.recovery_status(&id("database")).await.unwrap();
            if recovery.restart_attempts == 3 && !recovery.propagation_errors.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .unwrap()
            .state()
            .await,
        ProcessState::Failed
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .blocked_by,
        Some(id("database"))
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    assert!(events.try_recv().is_err());
    assert_eq!(*control.stops.lock().await, ["api", "api", "api", "api"]);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn shutdown_joins_supervisor_and_cancels_pending_retries() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    release_starts(&control);
    enable_on_failure(&orchestrator, &["api"]).await;
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    exit(&control, "api", false);
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    tokio::time::timeout(
        Duration::from_millis(250),
        orchestrator.shutdown_supervision(),
    )
    .await
    .unwrap()
    .unwrap();
    no_restart(&mut events).await;
    assert!(matches!(
        orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await,
        Err(OrchestrationError::SupervisionStopped)
    ));
}

#[tokio::test]
async fn dropping_orchestrator_releases_supervisor_owned_service_handles() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    release_starts(&control);
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    let services = Arc::downgrade(&orchestrator.services);
    drop(orchestrator);
    tokio::time::timeout(TEST_TIMEOUT, async {
        while services.upgrade().is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("supervisor must release managed lifecycles on drop");
}

#[test]
fn rejects_invalid_shutdown_timeouts() {
    for timeout in [Duration::ZERO, Duration::MAX] {
        assert!(matches!(
            options(1).with_shutdown_timeout(timeout),
            Err(OrchestrationError::InvalidShutdownTimeout)
        ));
    }
}

#[tokio::test]
async fn permanent_startup_failure_stops_after_three_automatic_retries() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &["api"]);
    release_starts(&control);
    enable_on_failure(&orchestrator, &["api"]).await;
    assert!(
        orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await
            .is_err()
    );
    for _ in 0..4 {
        assert_eq!(next_event(&mut events).await, "api");
    }
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        3
    );
    no_restart(&mut events).await;
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn failed_manual_stop_still_cancels_pending_automatic_restart() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    release_starts(&control);
    enable_on_failure(&orchestrator, &["api"]).await;
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    exit(&control, "api", false);
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    control.stop_failures["api"].store(1, Ordering::SeqCst);
    assert!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .stop(TEST_TIMEOUT)
            .await
            .is_err()
    );
    no_restart(&mut events).await;
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn manual_start_handles_failure_before_supervisor_can_acquire_project_lock() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    release_starts(&control);
    orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    next_event(&mut events).await;
    let operation = orchestrator.operation.lock().await;
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .start_selected(&[id("database")], options(1), &CancellationToken::new())
            .await
    });
    tokio::task::yield_now().await;
    exit(&control, "database", false);
    wait_for_state(&orchestrator, "database", ProcessState::Failed).await;
    drop(operation);
    let report = task.await.unwrap().unwrap();
    assert_eq!(reported_ids(&report), ["database"]);
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Failed
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .blocked_by,
        Some(id("database"))
    );
    assert_eq!(*control.stops.lock().await, ["api", "database"]);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn native_crash_propagates_and_restarts_only_failed_dependency_with_bounded_attempts() {
    let directory =
        std::env::temp_dir().join(format!("devdeck-native-recovery-{}", std::process::id()));
    let store = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let services = [
        ("database", Vec::new()),
        ("api", vec![id("database")]),
        ("independent", Vec::new()),
    ]
    .into_iter()
    .map(|(name, dependencies)| {
        let mut environment = BTreeMap::from([
            (
                "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            ),
            (
                "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
                EnvironmentValue::Literal("small".to_owned()),
            ),
        ]);
        if name == "database" {
            environment.insert(
                "DEVDECK_PROCESS_TEST_FAIL_AFTER_MS".to_owned(),
                EnvironmentValue::Literal("500".to_owned()),
            );
        } else {
            environment.insert(
                "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            );
            environment.insert(
                "DEVDECK_PROCESS_TEST_HOLD_MS".to_owned(),
                EnvironmentValue::Literal("20000".to_owned()),
            );
        }
        Service::new(
            id(name),
            name,
            AdapterKind::NativeProcess,
            CommandSpec::new(
                std::env::current_exe().unwrap(),
                vec![
                    "--exact".to_owned(),
                    "infrastructure::native_process::tests::child_process_helper".to_owned(),
                    "--ignored".to_owned(),
                    "--nocapture".to_owned(),
                ],
            )
            .unwrap(),
            None,
            environment,
            true,
            dependencies,
        )
        .unwrap()
    })
    .collect();
    let orchestrator =
        ProjectOrchestrator::new(project(services), |_| NativeProcessAdapter, store).unwrap();
    for name in ["database", "api"] {
        orchestrator
            .set_restart_policy(&id(name), RestartPolicy::OnFailure)
            .await
            .unwrap();
    }
    orchestrator
        .run_all(options(3), &CancellationToken::new())
        .await
        .unwrap();
    let database = orchestrator.lifecycle(&id("database")).unwrap();
    let api = orchestrator.lifecycle(&id("api")).unwrap();
    let independent = orchestrator.lifecycle(&id("independent")).unwrap();
    let original = database.process_identity().await;
    let original_generation = database.restart_stamp().await.0;
    let dependent_identity = api.process_identity().await;
    let independent_identity = independent.process_identity().await;
    assert!(api.next_output().await.is_some());
    wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            if database.restart_stamp().await.0 >= original_generation + 3
                && database.state().await == ProcessState::Failed
                && database
                    .last_exit()
                    .await
                    .is_some_and(|exit| exit.code == Some(17))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("native crash loop should exhaust bounded restarts");
    assert_ne!(database.process_identity().await, original);
    assert_eq!(
        orchestrator
            .recovery_status(&id("database"))
            .await
            .unwrap()
            .restart_attempts,
        3
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .blocked_by,
        Some(id("database"))
    );
    assert_eq!(api.process_identity().await, dependent_identity);
    assert_eq!(
        api.last_error().await.unwrap().kind,
        AdapterErrorKind::DependencyFailed
    );
    assert_eq!(independent.state().await, ProcessState::Running);
    assert_eq!(independent.process_identity().await, independent_identity);
    orchestrator.shutdown_supervision().await.unwrap();
    for lifecycle in [api, database, independent] {
        lifecycle.stop(TEST_TIMEOUT).await.unwrap();
        tokio::time::timeout(TEST_TIMEOUT, async {
            while lifecycle.next_output().await.is_some() {}
        })
        .await
        .unwrap();
        assert_eq!(lifecycle.last_output_error().await, None);
    }
    let mut files = tokio::fs::read_dir(&directory).await.unwrap();
    let mut database_markers = 0;
    while let Some(file) = files.next_entry().await.unwrap() {
        let content = tokio::fs::read_to_string(file.path()).await.unwrap();
        for line in content.lines() {
            let entry: serde_json::Value = serde_json::from_str(line).unwrap();
            if entry["serviceId"] == "database" {
                database_markers += entry["content"]
                    .as_str()
                    .unwrap()
                    .matches("stdout marker\n")
                    .count();
            }
        }
    }
    assert_eq!(database_markers, 4);
    drop(files);
    tokio::fs::remove_dir_all(directory).await.unwrap();
}
