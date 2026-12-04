use super::*;

async fn running(
    services: Vec<Service>,
) -> (
    Arc<ProjectOrchestrator<TestAdapter>>,
    Arc<TestControl>,
    mpsc::UnboundedReceiver<String>,
) {
    let (orchestrator, control, mut events) = setup(services, &[]);
    for gate in control.gates.values() {
        gate.add_permits(16);
    }
    let report = orchestrator
        .run_all(options(4), &CancellationToken::new())
        .await
        .unwrap();
    for _ in &report.services {
        next_event(&mut events).await;
    }
    (orchestrator, control, events)
}

fn partial(error: OrchestrationError) -> StopReport {
    match error {
        OrchestrationError::StopFailed { report, .. } => *report,
        error => panic!("expected partial shutdown report: {error:?}"),
    }
}

fn diamond() -> Vec<Service> {
    vec![
        service("web", &["api", "worker"], true),
        service("api", &["database"], true),
        service("worker", &["database"], true),
        service("database", &[], true),
        service("independent", &[], true),
    ]
}

#[tokio::test]
async fn stops_dependents_before_shared_dependencies_and_confirms_exit() {
    let (orchestrator, control, _) = running(vec![
        service("web", &["api", "worker"], true),
        service("api", &["database"], true),
        service("worker", &["database"], true),
        service("database", &[], true),
    ])
    .await;
    let report = orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        report.stopped,
        [id("web"), id("worker"), id("api"), id("database")]
    );
    assert_eq!(
        *control.stops.lock().await,
        ["web", "worker", "api", "database"]
    );
    assert!(report.already_stopped.is_empty());
    assert!(report.remaining.is_empty());
    assert!(report.failures.is_empty());
    assert!(report.blocked.is_empty());
    assert!(!report.cancelled);
    for name in ["web", "worker", "api", "database"] {
        let lifecycle = orchestrator.lifecycle(&id(name)).unwrap();
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
        assert_eq!(
            lifecycle.last_exit().await,
            Some(ProcessExit {
                code: Some(0),
                success: true
            })
        );
    }
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn empty_and_repeated_stop_all_are_idempotent() {
    let (empty, _, _) = setup(Vec::new(), &[]);
    let report = empty
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert!(report.stopped.is_empty());
    assert!(report.already_stopped.is_empty());
    let (orchestrator, control, _) = running(vec![service("api", &[], true)]).await;
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    let report = orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert!(report.stopped.is_empty());
    assert_eq!(report.already_stopped, [id("api")]);
    assert_eq!(*control.stops.lock().await, ["api"]);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn failed_dependent_protects_transitive_dependencies_and_preserves_independent_progress() {
    let (orchestrator, control, _) = running(diamond()).await;
    control.stop_failures["web"].store(1, Ordering::SeqCst);
    let report = partial(
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .unwrap_err(),
    );
    assert_eq!(report.stopped, [id("independent")]);
    assert_eq!(
        report.remaining,
        [id("web"), id("worker"), id("api"), id("database")]
    );
    assert_eq!(
        report.blocked,
        [
            ServiceStopBlocked {
                service_id: id("worker"),
                dependent_id: id("web")
            },
            ServiceStopBlocked {
                service_id: id("api"),
                dependent_id: id("web")
            },
            ServiceStopBlocked {
                service_id: id("database"),
                dependent_id: id("web")
            },
        ]
    );
    assert!(matches!(&report.failures[..], [ServiceStopFailure {
        service_id, source: LifecycleError::Adapter(error),
    }] if service_id == &id("web") && error.message == "Test cleanup failed"));
    assert_eq!(*control.stops.lock().await, ["web", "independent"]);
    for name in ["worker", "api", "database"] {
        assert_eq!(
            orchestrator.lifecycle(&id(name)).unwrap().state().await,
            ProcessState::Running
        );
    }
    assert_eq!(
        orchestrator.lifecycle(&id("web")).unwrap().state().await,
        ProcessState::Failed
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn repeated_stop_all_retries_failed_branch_without_stopping_completed_services_again() {
    let (orchestrator, control, _) = running(diamond()).await;
    control.stop_failures["web"].store(1, Ordering::SeqCst);
    assert!(
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .is_err()
    );
    let report = orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        report.stopped,
        [id("web"), id("worker"), id("api"), id("database")]
    );
    assert_eq!(report.already_stopped, [id("independent")]);
    assert!(report.remaining.is_empty());
    assert_eq!(
        *control.stops.lock().await,
        ["web", "independent", "web", "worker", "api", "database"]
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn preserves_all_independent_stop_errors() {
    let (orchestrator, control, _) = running(vec![
        service("one", &[], true),
        service("two", &[], true),
        service("three", &[], true),
    ])
    .await;
    control.stop_failures["one"].store(1, Ordering::SeqCst);
    control.stop_failures["three"].store(1, Ordering::SeqCst);
    let report = partial(
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .unwrap_err(),
    );
    assert_eq!(report.stopped, [id("two")]);
    assert_eq!(report.remaining, [id("three"), id("one")]);
    assert_eq!(
        report
            .failures
            .iter()
            .map(|failure| failure.service_id.clone())
            .collect::<Vec<_>>(),
        [id("three"), id("one")]
    );
    assert!(report.blocked.is_empty());
    assert_eq!(*control.stops.lock().await, ["three", "two", "one"]);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn stop_timeout_preserves_dependencies_and_allows_safe_retry() {
    let (orchestrator, control, _) = running(vec![
        service("database", &[], true),
        service("api", &["database"], true),
    ])
    .await;
    control.stop_delays_ms["api"].store(1000, Ordering::SeqCst);
    let report = partial(
        orchestrator
            .stop_all(Duration::from_millis(10), &CancellationToken::new())
            .await
            .unwrap_err(),
    );
    assert!(matches!(&report.failures[..], [ServiceStopFailure {
        service_id, source: LifecycleError::Timeout { phase: "stop" },
    }] if service_id == &id("api")));
    assert_eq!(report.remaining, [id("api"), id("database")]);
    assert_eq!(
        report.blocked,
        [ServiceStopBlocked {
            service_id: id("database"),
            dependent_id: id("api")
        }]
    );
    let error = orchestrator
        .lifecycle(&id("api"))
        .unwrap()
        .last_error()
        .await
        .unwrap();
    assert_eq!(error.kind, AdapterErrorKind::Timeout);
    assert!(error.retryable);
    control.stop_delays_ms["api"].store(0, Ordering::SeqCst);
    assert!(
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .is_ok()
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn cancellation_before_stop_or_while_waiting_has_no_stop_side_effects() {
    let (orchestrator, control, _) = running(vec![service("api", &[], true)]).await;
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert!(matches!(
        orchestrator.stop_all(TEST_TIMEOUT, &cancellation).await,
        Err(OrchestrationError::Cancelled)
    ));
    let operation = orchestrator.operation.lock().await;
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .stop_all(TEST_TIMEOUT, &task_cancellation)
            .await
    });
    tokio::task::yield_now().await;
    cancellation.cancel();
    assert!(matches!(
        tokio::time::timeout(TEST_TIMEOUT, task)
            .await
            .unwrap()
            .unwrap(),
        Err(OrchestrationError::Cancelled)
    ));
    assert!(control.stops.lock().await.is_empty());
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Running
    );
    assert!(
        !orchestrator.services[&id("api")]
            .recovery
            .lock()
            .await
            .stop_requested
    );
    drop(operation);
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn cancellation_finishes_current_stop_before_returning_partial_report() {
    let (orchestrator, control, _) = running(vec![
        service("database", &[], true),
        service("api", &["database"], true),
    ])
    .await;
    control.stop_delays_ms["api"].store(100, Ordering::SeqCst);
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .stop_all(TEST_TIMEOUT, &task_cancellation)
            .await
    });
    tokio::time::timeout(TEST_TIMEOUT, async {
        while control.stops.lock().await.is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    cancellation.cancel();
    let report = partial(task.await.unwrap().unwrap_err());
    assert!(report.cancelled);
    assert_eq!(report.stopped, [id("api")]);
    assert_eq!(report.remaining, [id("database")]);
    assert!(report.failures.is_empty());
    assert_eq!(*control.stops.lock().await, ["api"]);
    assert!(
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .is_ok()
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn partial_shutdown_still_propagates_unavailability_without_restarting_remaining_services() {
    for success in [false, true] {
        let (orchestrator, control, mut events) = running(vec![
            service("database", &[], true),
            service("api", &["database"], true),
            service("web", &["api"], true),
            service("independent", &[], true),
        ])
        .await;
        for name in ["database", "api"] {
            orchestrator
                .set_restart_policy(&id(name), RestartPolicy::OnFailure)
                .await
                .unwrap();
        }
        control.stop_delays_ms["web"].store(100, Ordering::SeqCst);
        let cancellation = CancellationToken::new();
        let task_cancellation = cancellation.clone();
        let task_orchestrator = orchestrator.clone();
        let task = tokio::spawn(async move {
            task_orchestrator
                .stop_all(TEST_TIMEOUT, &task_cancellation)
                .await
        });
        tokio::time::timeout(TEST_TIMEOUT, async {
            while control.stops.lock().await.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        cancellation.cancel();
        let report = partial(task.await.unwrap().unwrap_err());
        assert_eq!(report.stopped, [id("web")]);
        control.exits["database"].send_replace(Some(ProcessExit {
            code: Some(if success { 0 } else { 17 }),
            success,
        }));
        tokio::time::timeout(TEST_TIMEOUT, async {
            while orchestrator.lifecycle(&id("api")).unwrap().state().await != ProcessState::Failed
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("remaining dependency failure should stop its active dependent");
        assert_eq!(
            orchestrator.lifecycle(&id("web")).unwrap().state().await,
            ProcessState::Stopped
        );
        assert_eq!(
            orchestrator
                .lifecycle(&id("independent"))
                .unwrap()
                .state()
                .await,
            ProcessState::Running
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(1100), events.recv())
                .await
                .is_err()
        );
        assert_eq!(
            orchestrator
                .recovery_status(&id("database"))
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
                .restart_attempts,
            0
        );
        orchestrator.shutdown_supervision().await.unwrap();
    }
}

#[tokio::test]
async fn stop_all_suppresses_pending_restarts_and_manual_start_restores_policy() {
    let (orchestrator, control, mut events) = running(vec![service("api", &[], true)]).await;
    orchestrator
        .set_restart_policy(&id("api"), RestartPolicy::OnFailure)
        .await
        .unwrap();
    control.exits["api"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        1
    );
    control.exits["api"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    tokio::time::timeout(TEST_TIMEOUT, async {
        while orchestrator.lifecycle(&id("api")).unwrap().state().await != ProcessState::Failed {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(1100), events.recv())
            .await
            .is_err()
    );
    let status = orchestrator.recovery_status(&id("api")).await.unwrap();
    assert_eq!(status.policy, RestartPolicy::OnFailure);
    assert_eq!(status.restart_attempts, 1);
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Stopped
    );
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(
        orchestrator
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .restart_attempts,
        0
    );
    control.exits["api"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    assert_eq!(next_event(&mut events).await, "api");
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn stop_all_does_not_reapply_old_failure_events_to_stopped_dependents() {
    let (orchestrator, control, _) = running(vec![
        service("database", &[], true),
        service("api", &["database"], true),
    ])
    .await;
    let operation = orchestrator.operation.lock().await;
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
    });
    tokio::task::yield_now().await;
    control.exits["database"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    tokio::time::timeout(TEST_TIMEOUT, async {
        while orchestrator
            .lifecycle(&id("database"))
            .unwrap()
            .state()
            .await
            != ProcessState::Failed
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop(operation);
    task.await.unwrap().unwrap();
    orchestrator.notifications.notify_one();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Stopped
    );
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
            .recovery_status(&id("api"))
            .await
            .unwrap()
            .blocked_by,
        None
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn stop_all_works_after_supervisor_shutdown_and_includes_disabled_managed_services() {
    let (orchestrator, control, mut events) = setup(vec![service("disabled", &[], false)], &[]);
    control.release("disabled");
    orchestrator
        .lifecycle(&id("disabled"))
        .unwrap()
        .start(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(next_event(&mut events).await, "disabled");
    orchestrator.shutdown_supervision().await.unwrap();
    let report = orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.stopped, [id("disabled")]);
    assert_eq!(*control.stops.lock().await, ["disabled"]);
}

#[tokio::test]
async fn failed_start_without_runtime_is_stopped_without_an_adapter_stop() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &["api"]);
    control.release("api");
    assert!(
        orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await
            .is_err()
    );
    next_event(&mut events).await;
    let report = orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.stopped, [id("api")]);
    assert!(control.stops.lock().await.is_empty());
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Stopped
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn invalid_shutdown_timeouts_leave_running_services_untouched() {
    let (orchestrator, control, _) = running(vec![service("api", &[], true)]).await;
    for timeout in [Duration::ZERO, Duration::MAX] {
        assert!(matches!(
            orchestrator
                .stop_all(timeout, &CancellationToken::new())
                .await,
            Err(OrchestrationError::InvalidShutdownTimeout)
        ));
    }
    assert!(control.stops.lock().await.is_empty());
    assert!(
        !orchestrator.services[&id("api")]
            .recovery
            .lock()
            .await
            .stop_requested
    );
    orchestrator.shutdown_supervision().await.unwrap();
}

fn native_service(name: &str, dependencies: Vec<ServiceId>, mode: &str) -> Service {
    let mut environment = BTreeMap::from([
        (
            "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
            EnvironmentValue::Literal("1".to_owned()),
        ),
        (
            "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
            EnvironmentValue::Literal("small".to_owned()),
        ),
        (
            "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
            EnvironmentValue::Literal("1".to_owned()),
        ),
        (
            "DEVDECK_PROCESS_TEST_HOLD_MS".to_owned(),
            EnvironmentValue::Literal("20000".to_owned()),
        ),
    ]);
    if mode == "descendant" {
        environment.insert(
            "DEVDECK_PROCESS_TEST_SPAWN_DESCENDANT".to_owned(),
            EnvironmentValue::Literal("1".to_owned()),
        );
        environment.insert(
            "DEVDECK_PROCESS_TEST_DESCENDANT_HOLD_MS".to_owned(),
            EnvironmentValue::Literal("20000".to_owned()),
        );
    } else if mode != "hold" {
        environment.insert(
            "DEVDECK_PROCESS_TEST_SHUTDOWN".to_owned(),
            EnvironmentValue::Literal(mode.to_owned()),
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
}

async fn output_until(lifecycle: &ServiceLifecycle<NativeProcessAdapter>, marker: &str) -> Vec<u8> {
    tokio::time::timeout(TEST_TIMEOUT, async {
        let mut output = Vec::new();
        while !String::from_utf8_lossy(&output).contains(marker) {
            output.extend(
                lifecycle
                    .next_output()
                    .await
                    .expect("native service should emit readiness marker")
                    .bytes,
            );
        }
        output
    })
    .await
    .expect("native service should start promptly")
}

#[tokio::test]
async fn native_stop_all_cleans_tree_and_handles_graceful_or_forced_exit_without_stopping_unrelated_process()
 {
    let directory = std::env::temp_dir().join(format!("devdeck-stop-all-{}", std::process::id()));
    let store = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let orchestrator = ProjectOrchestrator::new(
        project(vec![
            native_service("database", Vec::new(), "descendant"),
            native_service("api", vec![id("database")], "graceful"),
            native_service("web", vec![id("api")], "ignore"),
        ]),
        |_| NativeProcessAdapter,
        store,
    )
    .unwrap();
    let adapter = NativeProcessAdapter;
    let outside_service = native_service("outside", Vec::new(), "hold");
    let outside = adapter
        .start(adapter.prepare(&outside_service).await.unwrap())
        .await
        .unwrap();
    orchestrator
        .run_all(options(3), &CancellationToken::new())
        .await
        .unwrap();
    output_until(
        orchestrator.lifecycle(&id("database")).unwrap(),
        "managed-descendant-ready:",
    )
    .await;
    output_until(
        orchestrator.lifecycle(&id("api")).unwrap(),
        "shutdown-ready",
    )
    .await;
    output_until(
        orchestrator.lifecycle(&id("web")).unwrap(),
        "shutdown-ready",
    )
    .await;
    let report = tokio::time::timeout(
        Duration::from_secs(5),
        orchestrator.stop_all(TEST_TIMEOUT, &CancellationToken::new()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(report.stopped, [id("web"), id("api"), id("database")]);
    assert!(report.remaining.is_empty());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), outside.wait_for_exit())
            .await
            .is_err()
    );
    let api = orchestrator.lifecycle(&id("api")).unwrap();
    let mut api_output = Vec::new();
    for name in ["web", "api", "database"] {
        let lifecycle = orchestrator.lifecycle(&id(name)).unwrap();
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
        assert!(lifecycle.last_exit().await.is_some());
        tokio::time::timeout(TEST_TIMEOUT, async {
            while let Some(output) = lifecycle.next_output().await {
                if name == "api" {
                    api_output.extend(output.bytes);
                }
            }
        })
        .await
        .expect("managed descendants must close inherited output pipes");
        assert_eq!(lifecycle.last_output_error().await, None);
    }
    let cooperative_exit = api.last_exit().await.unwrap();
    #[cfg(unix)]
    assert_eq!(cooperative_exit.code, Some(0));
    if cooperative_exit.success {
        assert!(String::from_utf8_lossy(&api_output).contains("graceful-stop"));
    } else {
        #[cfg(windows)]
        assert_eq!(cooperative_exit.code, Some(1));
    }
    assert!(
        !orchestrator
            .lifecycle(&id("web"))
            .unwrap()
            .last_exit()
            .await
            .unwrap()
            .success
    );
    adapter.stop(&outside, TEST_TIMEOUT).await.unwrap();
    outside.wait_for_exit().await.unwrap();
    orchestrator.shutdown_supervision().await.unwrap();
    tokio::fs::remove_dir_all(directory).await.unwrap();
}
