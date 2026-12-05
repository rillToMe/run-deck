use super::*;
use crate::domain::{HealthCheck, HealthProbe, ListenPort, ReadinessPolicy, ReadinessState};

fn checked_service(name: &str, dependencies: &[&str]) -> Service {
    service(name, dependencies, true)
        .with_health_check(Some(HealthCheck {
            probe: HealthProbe::ProcessAlive {},
            interval_ms: 100,
            timeout_ms: 30,
            retries: 1,
        }))
        .expect("health check")
        .with_startup_policy(vec![], ReadinessPolicy::HealthCheck)
        .expect("readiness policy")
}

fn configured_options(parallelism: usize, timeout: Duration) -> StartOptions {
    StartOptions::new(parallelism, timeout, DependencyReadiness::Configured).expect("options")
}

async fn wait_readiness<A: ServiceAdapter + 'static>(
    orchestrator: &ProjectOrchestrator<A>,
    name: &str,
    readiness: ReadinessState,
) {
    tokio::time::timeout(TEST_TIMEOUT, async {
        loop {
            let snapshot = orchestrator
                .lifecycle(&id(name))
                .expect("lifecycle")
                .snapshot();
            if snapshot.state == ProcessState::Running && snapshot.readiness == readiness {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("readiness state");
}

#[tokio::test]
async fn configured_readiness_gates_dependents_while_independent_services_start() {
    let (orchestrator, control, _events) = setup(
        vec![
            service("api", &["database"], true),
            checked_service("database", &[]),
            service("independent", &[], true),
        ],
        &[],
    );
    control.healthy["database"].store(false, Ordering::SeqCst);
    for name in ["api", "database", "independent"] {
        control.release(name);
    }
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(
                configured_options(2, TEST_TIMEOUT),
                &CancellationToken::new(),
            )
            .await
    });
    wait_readiness(&orchestrator, "database", ReadinessState::NotReady).await;
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .state()
            .await,
        ProcessState::Stopped
    );
    tokio::time::timeout(TEST_TIMEOUT, async {
        while orchestrator
            .lifecycle(&id("independent"))
            .expect("independent")
            .state()
            .await
            != ProcessState::Running
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("independent startup");
    control.healthy["database"].store(true, Ordering::SeqCst);
    let report = startup.await.expect("task").expect("ready startup");
    assert_eq!(report.services.len(), 3);
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database")
            .snapshot()
            .readiness,
        ReadinessState::Ready
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .snapshot()
            .readiness,
        ReadinessState::NotChecked
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop");
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn readiness_timeout_keeps_root_managed_blocks_dependents_and_allows_late_recovery() {
    let (orchestrator, control, _events) = setup(
        vec![
            service("api", &["database"], true),
            checked_service("database", &[]),
        ],
        &[],
    );
    control.healthy["database"].store(false, Ordering::SeqCst);
    control.release("database");
    let result = orchestrator
        .run_all(
            configured_options(2, Duration::from_millis(150)),
            &CancellationToken::new(),
        )
        .await
        .expect_err("readiness deadline");
    assert!(
        matches!(result, OrchestrationError::StartupFailed { ref failures, .. } if failures.iter().any(|failure| matches!(failure, ServiceStartFailure::Lifecycle { source: LifecycleError::Adapter(error), .. } if error.kind == AdapterErrorKind::ReadinessTimeout)))
    );
    let database = orchestrator.lifecycle(&id("database")).expect("database");
    assert_eq!(database.state().await, ProcessState::Running);
    assert_eq!(database.snapshot().readiness, ReadinessState::NotReady);
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .state()
            .await,
        ProcessState::Failed
    );
    assert_eq!(control.next_identity.load(Ordering::SeqCst), 2);
    control.healthy["database"].store(true, Ordering::SeqCst);
    wait_readiness(&orchestrator, "database", ReadinessState::Ready).await;
    assert!(database.last_error().await.is_none());
    control.release("api");
    let retry = orchestrator
        .start_selected(
            &[id("api")],
            configured_options(2, TEST_TIMEOUT),
            &CancellationToken::new(),
        )
        .await
        .expect("retry");
    assert!(
        retry
            .services
            .iter()
            .find(|service| service.service_id == id("database"))
            .expect("database reused")
            .already_running
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop");
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn queued_dependent_rechecks_readiness_after_a_dependency_degrades() {
    let (orchestrator, control, mut events) = setup(
        vec![
            checked_service("database", &[]),
            service("busy", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    control.release("database");
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(
                configured_options(1, TEST_TIMEOUT),
                &CancellationToken::new(),
            )
            .await
    });
    assert_eq!(next_event(&mut events).await, "database");
    assert_eq!(next_event(&mut events).await, "busy");
    control.healthy["database"].store(false, Ordering::SeqCst);
    wait_readiness(&orchestrator, "database", ReadinessState::NotReady).await;
    control.release("busy");
    let result = startup
        .await
        .expect("task")
        .expect_err("dependency lost readiness");
    assert!(
        matches!(result, OrchestrationError::StartupFailed { ref failures, .. } if failures.iter().any(|failure| matches!(failure, ServiceStartFailure::DependencyNotReady { service_id, .. } if *service_id == id("api"))))
    );
    assert!(events.try_recv().is_err());
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop");
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn cancelled_readiness_wait_releases_startup_locks_for_stop_all() {
    let (orchestrator, control, _events) = setup(
        vec![
            checked_service("database", &[]),
            service("api", &["database"], true),
        ],
        &[],
    );
    control.healthy["database"].store(false, Ordering::SeqCst);
    control.release("database");
    let cancellation = CancellationToken::new();
    let request = cancellation.clone();
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(configured_options(2, TEST_TIMEOUT), &request)
            .await
    });
    wait_readiness(&orchestrator, "database", ReadinessState::NotReady).await;
    cancellation.cancel();
    let result = startup
        .await
        .expect("task")
        .expect_err("cancelled readiness");
    assert!(matches!(
        result,
        OrchestrationError::StartupFailed {
            cancelled: true,
            ..
        }
    ));
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop after cancellation");
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database")
            .state()
            .await,
        ProcessState::Stopped
    );
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn aborted_readiness_wait_retains_runtime_until_explicit_cleanup() {
    let (orchestrator, control, _events) = setup(vec![checked_service("database", &[])], &[]);
    control.healthy["database"].store(false, Ordering::SeqCst);
    control.release("database");
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(
                configured_options(1, TEST_TIMEOUT),
                &CancellationToken::new(),
            )
            .await
    });
    wait_readiness(&orchestrator, "database", ReadinessState::NotReady).await;
    startup.abort();
    assert!(startup.await.expect_err("aborted startup").is_cancelled());
    assert!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database")
            .runtime_info()
            .await
            .is_some()
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("cleanup");
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn exit_before_readiness_finishes_startup_without_starting_dependents() {
    let (orchestrator, control, mut events) = setup(
        vec![
            checked_service("database", &[]),
            service("api", &["database"], true),
        ],
        &[],
    );
    control.healthy["database"].store(false, Ordering::SeqCst);
    control.release("database");
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(
                configured_options(2, TEST_TIMEOUT),
                &CancellationToken::new(),
            )
            .await
    });
    assert_eq!(next_event(&mut events).await, "database");
    wait_readiness(&orchestrator, "database", ReadinessState::NotReady).await;
    control.exits["database"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    startup
        .await
        .expect("task")
        .expect_err("process exited before readiness");
    assert!(events.try_recv().is_err());
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database")
            .snapshot()
            .readiness,
        ReadinessState::NotReady
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("cleanup");
    orchestrator.shutdown_supervision().await.expect("join");
}

#[tokio::test]
async fn native_tcp_readiness_waits_for_child_bind_before_starting_dependent() {
    let probe = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("free port");
    let address = probe.local_addr().expect("address");
    drop(probe);
    let mut services = Vec::new();
    for (name, dependencies) in [("server", vec![]), ("api", vec![id("server")])] {
        let mut environment = BTreeMap::from([
            (
                "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            ),
            (
                "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                EnvironmentValue::Literal("1".to_owned()),
            ),
            (
                "DEVDECK_PROCESS_TEST_HOLD_MS".to_owned(),
                EnvironmentValue::Literal("30000".to_owned()),
            ),
        ]);
        if name == "server" {
            environment.insert(
                "DEVDECK_PROCESS_TEST_LISTEN".to_owned(),
                EnvironmentValue::Literal(address.to_string()),
            );
            environment.insert(
                "DEVDECK_PROCESS_TEST_LISTEN_DELAY_MS".to_owned(),
                EnvironmentValue::Literal("500".to_owned()),
            );
        }
        let mut service = Service::new(
            id(name),
            name,
            AdapterKind::NativeProcess,
            CommandSpec::new(
                std::env::current_exe().expect("test executable"),
                vec![
                    "--exact".to_owned(),
                    "infrastructure::native_process::tests::child_process_helper".to_owned(),
                    "--ignored".to_owned(),
                    "--nocapture".to_owned(),
                ],
            )
            .expect("command"),
            None,
            environment,
            true,
            dependencies,
        )
        .expect("service");
        if name == "server" {
            service = service
                .with_health_check(Some(HealthCheck {
                    probe: HealthProbe::Tcp {
                        host: "127.0.0.1".to_owned(),
                        port: address.port(),
                    },
                    interval_ms: 100,
                    timeout_ms: 50,
                    retries: 0,
                }))
                .expect("check")
                .with_startup_policy(
                    vec![ListenPort {
                        host: address.ip(),
                        port: address.port(),
                    }],
                    ReadinessPolicy::HealthCheck,
                )
                .expect("policy");
        }
        services.push(service);
    }
    let orchestrator = Arc::new(
        ProjectOrchestrator::new(
            project(services),
            |_| NativeProcessAdapter,
            Arc::new(TestOutputSink),
        )
        .expect("orchestrator"),
    );
    let active = orchestrator.clone();
    let startup = tokio::spawn(async move {
        active
            .run_all(
                configured_options(2, TEST_TIMEOUT),
                &CancellationToken::new(),
            )
            .await
    });
    wait_readiness(&orchestrator, "server", ReadinessState::NotReady).await;
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .state()
            .await,
        ProcessState::Stopped
    );
    let report = startup.await.expect("task").expect("TCP ready");
    assert_eq!(reported_ids(&report), ["server", "api"]);
    assert_eq!(
        orchestrator
            .lifecycle(&id("server"))
            .expect("server")
            .snapshot()
            .readiness,
        ReadinessState::Ready
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop");
    orchestrator.shutdown_supervision().await.expect("join");
    tokio::net::TcpListener::bind(address)
        .await
        .expect("managed port released");
}

#[tokio::test]
async fn automatic_restart_waits_for_readiness_and_leaves_failed_dependents_for_manual_start() {
    let (orchestrator, control, _events) = setup(
        vec![
            checked_service("database", &[]),
            service("api", &["database"], true),
        ],
        &[],
    );
    control.release("database");
    control.release("database");
    control.release("api");
    orchestrator
        .set_restart_policy(&id("database"), RestartPolicy::OnFailure)
        .await
        .expect("restart policy");
    orchestrator
        .run_all(
            configured_options(2, Duration::from_millis(300)),
            &CancellationToken::new(),
        )
        .await
        .expect("initial startup");
    control.healthy["database"].store(false, Ordering::SeqCst);
    control.exits["database"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    tokio::time::timeout(TEST_TIMEOUT, async {
        loop {
            let recovery = orchestrator.recovery_status(&id("database")).await.expect("recovery");
            if recovery.restart_attempts == 1 && matches!(recovery.last_error, Some(LifecycleError::Adapter(error)) if error.kind == AdapterErrorKind::ReadinessTimeout) { break; }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.expect("automatic restart readiness timeout");
    assert_eq!(
        orchestrator
            .lifecycle(&id("database"))
            .expect("database")
            .state()
            .await,
        ProcessState::Running
    );
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .state()
            .await,
        ProcessState::Failed
    );
    control.healthy["database"].store(true, Ordering::SeqCst);
    wait_readiness(&orchestrator, "database", ReadinessState::Ready).await;
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .expect("API")
            .state()
            .await,
        ProcessState::Failed
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .expect("stop");
    orchestrator.shutdown_supervision().await.expect("join");
}
