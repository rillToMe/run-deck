use super::*;
use crate::{
    application::{DependencyReadiness, LifecycleError, OrchestrationError},
    domain::{
        AdapterError, AdapterErrorKind, AdapterKind, AdapterOperation, AdapterRuntime,
        HealthStatus, ProcessExit, ProcessIdentity, ProcessOutput, RuntimeInfo,
    },
    infrastructure::SqliteProjectRepository,
};
use std::{future::Future, pin::Pin, sync::atomic::AtomicUsize};
use tokio::sync::Semaphore;

struct Sink;
impl ProcessOutputSink for Sink {
    fn persist<'a>(
        &'a self,
        _: &'a ProjectId,
        _: &'a Service,
        _: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}
struct Control {
    gate: Semaphore,
    preparing: watch::Sender<bool>,
    starts: AtomicUsize,
    stops: AtomicUsize,
    fail_stop: AtomicBool,
}
struct Adapter(Arc<Control>);
struct TestRuntime {
    id: ServiceId,
    identity: u64,
    exit: watch::Sender<Option<ProcessExit>>,
    output_pending: AtomicBool,
}
impl ServiceAdapter for Adapter {
    type Prepared = ServiceId;
    type Runtime = TestRuntime;
    fn kind(&self) -> AdapterKind {
        AdapterKind::NativeProcess
    }
    async fn validate(&self, _: &Service) -> Result<(), AdapterError> {
        Ok(())
    }
    async fn prepare(&self, service: &Service) -> Result<ServiceId, AdapterError> {
        self.0.preparing.send_replace(true);
        if service.id().as_str() == "broken" {
            return Err(AdapterError::new(
                service.id().clone(),
                AdapterOperation::Prepare,
                AdapterErrorKind::ExecutableNotFound,
                "private-value",
                false,
            ));
        }
        self.0
            .gate
            .acquire()
            .await
            .expect("test gate should stay open")
            .forget();
        Ok(service.id().clone())
    }
    async fn start(&self, id: ServiceId) -> Result<TestRuntime, AdapterError> {
        Ok(TestRuntime {
            id,
            identity: self.0.starts.fetch_add(1, Ordering::SeqCst) as u64 + 1,
            exit: watch::channel(None).0,
            output_pending: AtomicBool::new(true),
        })
    }
    async fn health_check(&self, _: &TestRuntime) -> Result<Option<HealthStatus>, AdapterError> {
        Ok(None)
    }
    async fn stop(&self, runtime: &TestRuntime, _: Duration) -> Result<(), AdapterError> {
        self.0.stops.fetch_add(1, Ordering::SeqCst);
        if self.0.fail_stop.swap(false, Ordering::SeqCst) {
            return Err(AdapterError::new(
                runtime.id.clone(),
                AdapterOperation::Stop,
                AdapterErrorKind::Io,
                "private-value",
                true,
            ));
        }
        runtime.exit.send_replace(Some(ProcessExit {
            code: Some(0),
            success: true,
        }));
        Ok(())
    }
}
impl AdapterRuntime for TestRuntime {
    async fn next_output(&self) -> Option<ProcessOutput> {
        self.output_pending
            .swap(false, Ordering::SeqCst)
            .then(|| ProcessOutput {
                stream: crate::domain::OutputStream::Stdout,
                bytes: b"last process output".to_vec(),
            })
    }
    fn runtime_info(&self) -> RuntimeInfo {
        RuntimeInfo {
            process_id: None,
            process_identity: Some(ProcessIdentity {
                instance_id: self.identity,
                process_id: None,
            }),
            endpoints: Vec::new(),
            exit_code: None,
        }
    }
    async fn wait_for_exit(&self) -> Result<ProcessExit, AdapterError> {
        let mut receiver = self.exit.subscribe();
        loop {
            if let Some(exit) = receiver.borrow().clone() {
                return Ok(exit);
            }
            receiver
                .changed()
                .await
                .expect("test exit channel should stay open");
        }
    }
}

fn id() -> ProjectId {
    ProjectId::new("runtime-test").expect("test ID should be valid")
}
fn draft(broken: bool) -> ProjectDraft {
    let service = |id: &str| serde_json::json!({ "id": id, "name": id, "adapter": "native_process", "command": { "executable": "app", "arguments": [] }, "workingDirectory": null, "environment": {}, "enabled": true, "dependencies": [] });
    let mut services = vec![service("api")];
    if broken {
        services.push(service("broken"));
    }
    serde_json::from_value(serde_json::json!({ "id": "runtime-test", "name": "Test", "rootDirectory": "C:/test", "services": services })).expect("test draft should deserialize")
}
async fn setup(
    permits: usize,
    broken: bool,
) -> (
    Arc<RuntimeController<Adapter>>,
    SqliteProjectRepository,
    Arc<Control>,
) {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test DB should open");
    let repository = SqliteProjectRepository::from_pool(pool)
        .await
        .expect("test migration should apply");
    crate::application::create_project(&repository, draft(broken))
        .await
        .expect("test project should save");
    let control = Arc::new(Control {
        gate: Semaphore::new(permits),
        preparing: watch::channel(false).0,
        starts: AtomicUsize::new(0),
        stops: AtomicUsize::new(0),
        fail_stop: AtomicBool::new(false),
    });
    let adapter_control = control.clone();
    let options = StartOptions::new(
        2,
        Duration::from_secs(5),
        DependencyReadiness::ProcessRunning,
    )
    .expect("test options should be valid");
    (
        Arc::new(RuntimeController::new(
            move |_| Adapter(adapter_control.clone()),
            Arc::new(Sink),
            options,
            Duration::from_secs(1),
        )),
        repository,
        control,
    )
}
async fn wait_preparing(control: &Control) {
    let mut receiver = control.preparing.subscribe();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !*receiver.borrow_and_update() {
            receiver
                .changed()
                .await
                .expect("preparing channel should stay open");
        }
    })
    .await
    .expect("startup should reach prepare");
}

#[tokio::test]
async fn stop_all_cancels_startup_and_concurrent_commands_cannot_duplicate_processes() {
    let (controller, repository, control) = setup(0, false).await;
    let running = controller.clone();
    let storage = repository.clone();
    let start = tokio::spawn(async move {
        running
            .control(&storage, id(), RuntimeAction::RunAll, None)
            .await
    });
    wait_preparing(&control).await;
    let status = controller
        .status(&repository, id())
        .await
        .expect("status should load during startup");
    assert_eq!(status.services[0].state, ProcessState::Starting);
    assert!(status.can_stop_all);
    assert!(!status.can_edit_configuration);
    assert!(matches!(
        controller
            .control(&repository, id(), RuntimeAction::RunAll, None)
            .await,
        Err(RuntimeControlError::Busy)
    ));
    assert!(matches!(
        controller.update_project(&repository, draft(false)).await,
        Err(RuntimeControlError::ConfigurationInUse)
    ));
    assert!(matches!(
        controller
            .remove_project(&repository, id().as_str().to_owned())
            .await,
        Err(RuntimeControlError::ConfigurationInUse)
    ));
    let stopped = controller
        .control(&repository, id(), RuntimeAction::StopAll, None)
        .await
        .expect("Stop All should cancel and drain startup");
    assert_eq!(stopped.services[0].state, ProcessState::Stopped);
    start
        .await
        .expect("start task should join")
        .expect("cancelled request should return a result");
    assert_eq!(control.starts.load(Ordering::SeqCst), 0);
    control.gate.add_permits(1);
    controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("manual retry should start");
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
    assert!(controller.shutdown().await);
}

#[tokio::test]
async fn stop_all_cancels_running_service_waiting_for_readiness() {
    let (controller, repository, control) = setup(1, false).await;
    let value = serde_json::json!({ "id": "runtime-test", "name": "Test", "rootDirectory": "C:/test", "services": [{ "id": "api", "name": "API", "adapter": "native_process", "command": { "executable": "app", "arguments": [] }, "workingDirectory": null, "environment": {}, "enabled": true, "dependencies": [], "healthCheck": { "probe": { "type": "process_alive" }, "intervalMs": 100, "timeoutMs": 30, "retries": 0 }, "readinessPolicy": "health_check" }] });
    controller
        .update_project(&repository, serde_json::from_value(value).expect("draft"))
        .await
        .expect("save readiness policy");
    let active = controller.clone();
    let storage = repository.clone();
    let start = tokio::spawn(async move {
        active
            .control(&storage, id(), RuntimeAction::RunAll, None)
            .await
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let status = controller
                .status(&repository, id())
                .await
                .expect("snapshot");
            if status.services[0].state == ProcessState::Running
                && status.services[0].readiness == crate::domain::ReadinessState::NotReady
            {
                assert!(status.operation.is_some());
                assert!(status.can_stop_all);
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("running before ready");
    let stopped = controller
        .control(&repository, id(), RuntimeAction::StopAll, None)
        .await
        .expect("cancel readiness and stop");
    assert_eq!(stopped.services[0].state, ProcessState::Stopped);
    assert_eq!(
        stopped.services[0].readiness,
        crate::domain::ReadinessState::NotReady
    );
    start
        .await
        .expect("join startup")
        .expect("cancelled command returns snapshot");
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
    assert_eq!(control.stops.load(Ordering::SeqCst), 1);
    assert!(controller.shutdown().await);
}

#[tokio::test]
async fn aborted_control_releases_busy_flag_and_preserves_lifecycle_cleanup() {
    let (controller, repository, control) = setup(1, false).await;
    controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("first start should complete");
    controller
        .control(&repository, id(), RuntimeAction::StopAll, None)
        .await
        .expect("first stop should complete");
    control.preparing.send_replace(false);
    let running = controller.clone();
    let storage = repository.clone();
    let start = tokio::spawn(async move {
        running
            .control(&storage, id(), RuntimeAction::RunAll, None)
            .await
    });
    wait_preparing(&control).await;
    start.abort();
    assert!(matches!(start.await, Err(error) if error.is_cancelled()));
    let status = controller
        .status(&repository, id())
        .await
        .expect("status should remain accessible");
    assert!(status.operation.is_none());
    assert!(status.last_result.is_none());
    controller
        .control(&repository, id(), RuntimeAction::StopAll, None)
        .await
        .expect("interrupted lifecycle should be cleanable");
    control.gate.add_permits(1);
    controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("new manual start should succeed");
    assert_eq!(control.starts.load(Ordering::SeqCst), 2);
    assert!(controller.shutdown().await);
}

#[tokio::test]
async fn shutdown_failure_preserves_managed_services_and_allows_cleanup_retry() {
    let (controller, repository, control) = setup(1, false).await;
    controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("service should start");
    control.fail_stop.store(true, Ordering::SeqCst);
    assert!(!controller.shutdown().await);
    let status = controller
        .status(&repository, id())
        .await
        .expect("failed shutdown state should load");
    assert!(status.shutdown_failed);
    assert!(status.can_stop_all);
    assert!(!status.can_edit_configuration);
    assert!(
        !serde_json::to_string(&status)
            .expect("status should serialize")
            .contains("private-value")
    );
    controller
        .control(&repository, id(), RuntimeAction::StopAll, None)
        .await
        .expect("cleanup retry should complete");
    assert!(controller.shutdown().await);
    assert!(matches!(
        controller
            .control(&repository, id(), RuntimeAction::RunAll, None)
            .await,
        Err(RuntimeControlError::Closing)
    ));
}

#[tokio::test]
async fn partial_start_reports_safe_failure_and_keeps_successful_process_managed() {
    let (controller, repository, control) = setup(1, true).await;
    let status = controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("startup should report partial results");
    assert_eq!(
        status
            .last_result
            .as_ref()
            .expect("operation result")
            .outcome,
        "partial"
    );
    assert_eq!(status.services[0].state, ProcessState::Running);
    assert_eq!(control.starts.load(Ordering::SeqCst), 1);
    let json = serde_json::to_string(&status).expect("status should serialize");
    assert!(!json.contains("private-value"));
    assert!(json.contains("executable_not_found"));
    assert!(controller.shutdown().await);
}

#[tokio::test]
async fn shutdown_cancels_pending_start_before_allowing_application_exit() {
    let (controller, repository, control) = setup(0, false).await;
    let running = controller.clone();
    let storage = repository.clone();
    let start = tokio::spawn(async move {
        running
            .control(&storage, id(), RuntimeAction::RunAll, None)
            .await
    });
    wait_preparing(&control).await;
    assert!(controller.shutdown().await);
    start
        .await
        .expect("startup should join")
        .expect("cancelled startup result should remain available");
    assert_eq!(control.starts.load(Ordering::SeqCst), 0);
    assert!(matches!(
        controller
            .control(&repository, id(), RuntimeAction::RunAll, None)
            .await,
        Err(RuntimeControlError::Closing)
    ));
}

#[test]
fn error_result_does_not_serialize_internal_causes() {
    let result = RuntimeResult::new(
        RuntimeAction::RunAll,
        Err(OrchestrationError::InvalidParallelism),
    );
    assert_eq!(result.outcome, "failed");
    assert!(!result.issues.is_empty());
}

#[test]
fn readiness_timeout_returns_a_safe_actionable_error_code() {
    let result = RuntimeResult::new(
        RuntimeAction::Start,
        Err(OrchestrationError::StartupFailed {
            project_id: id(),
            started: vec![],
            not_started: vec![ServiceId::new("api").expect("ID")],
            cancelled: false,
            failures: vec![crate::application::ServiceStartFailure::Lifecycle {
                service_id: ServiceId::new("api").expect("ID"),
                source: LifecycleError::Adapter(AdapterError::new(
                    ServiceId::new("api").expect("ID"),
                    AdapterOperation::HealthCheck,
                    AdapterErrorKind::ReadinessTimeout,
                    "private-endpoint-token",
                    true,
                )),
            }],
        }),
    );
    let value = serde_json::to_value(result).expect("runtime error");
    assert_eq!(value["issues"][0]["code"], "readiness_timeout");
    assert!(
        value["issues"][0]["message"]
            .as_str()
            .expect("message")
            .contains("startup timeout")
    );
    assert!(!value.to_string().contains("private-endpoint-token"));
}

#[tokio::test]
async fn unsupported_adapter_keeps_configuration_editable_without_starting_a_runtime() {
    let (controller, repository, control) = setup(0, false).await;
    let mut value = serde_json::to_value(draft(false).into_project().expect("valid project"))
        .expect("project should serialize");
    value["services"][0]["adapter"] = serde_json::json!("ssh_tunnel");
    let updated: ProjectDraft = serde_json::from_value(value).expect("draft should deserialize");
    controller
        .update_project(&repository, updated)
        .await
        .expect("unsupported configuration can be stored");
    let status = controller
        .status(&repository, id())
        .await
        .expect("unsupported project should have explicit status");
    assert!(!status.can_run_all);
    assert!(status.can_edit_configuration);
    assert!(status.execution_unavailable.is_some());
    assert!(matches!(
        controller
            .control(&repository, id(), RuntimeAction::RunAll, None)
            .await,
        Err(RuntimeControlError::UnsupportedAdapter)
    ));
    assert_eq!(control.starts.load(Ordering::SeqCst), 0);
    controller
        .update_project(&repository, draft(false))
        .await
        .expect("configuration can be fixed");
    assert!(
        controller
            .status(&repository, id())
            .await
            .expect("fixed status should load")
            .can_run_all
    );
}

struct GatedSink {
    entered: watch::Sender<bool>,
    gate: Semaphore,
}
impl ProcessOutputSink for GatedSink {
    fn persist<'a>(
        &'a self,
        _: &'a ProjectId,
        _: &'a Service,
        _: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.entered.send_replace(true);
            self.gate
                .acquire()
                .await
                .expect("test persistence gate should stay open")
                .forget();
            Ok(())
        })
    }
}

#[tokio::test]
async fn shutdown_waits_for_last_output_persistence_before_finishing() {
    let (_, repository, control) = setup(1, false).await;
    let sink = Arc::new(GatedSink {
        entered: watch::channel(false).0,
        gate: Semaphore::new(0),
    });
    let adapter_control = control.clone();
    let controller = Arc::new(RuntimeController::new(
        move |_| Adapter(adapter_control.clone()),
        sink.clone(),
        StartOptions::new(
            1,
            Duration::from_secs(5),
            DependencyReadiness::ProcessRunning,
        )
        .expect("valid options"),
        Duration::from_secs(5),
    ));
    controller
        .control(&repository, id(), RuntimeAction::RunAll, None)
        .await
        .expect("service should start");
    let mut entered = sink.entered.subscribe();
    while !*entered.borrow_and_update() {
        entered
            .changed()
            .await
            .expect("persistence event should arrive");
    }
    let runtime = controller.clone();
    let shutdown = tokio::spawn(async move { runtime.shutdown().await });
    let mut changes = controller.subscribe();
    tokio::time::timeout(Duration::from_secs(5), async {
        while controller
            .status(&repository, id())
            .await
            .expect("status should load")
            .services[0]
            .state
            != ProcessState::Stopped
        {
            changes
                .changed()
                .await
                .expect("lifecycle state should change");
        }
    })
    .await
    .expect("process should stop before output persistence finishes");
    assert!(!shutdown.is_finished());
    sink.gate.add_permits(1);
    assert!(shutdown.await.expect("shutdown task should join"));
}
