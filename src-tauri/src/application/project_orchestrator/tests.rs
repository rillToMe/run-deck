use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
};

use tokio::sync::{Semaphore, mpsc, watch};

use super::*;
use crate::{
    domain::{
        AdapterError, AdapterErrorKind, AdapterOperation, AdapterRuntime, CommandSpec,
        EnvironmentValue, HealthStatus, ProcessExit, ProcessOutput, RuntimeInfo,
    },
    infrastructure::{NativeProcessAdapter, ProcessLogStore, ProcessLogStoreConfig},
};

mod concurrency;
mod individual_stop;
mod readiness;
mod recovery;
mod shutdown;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

fn id(value: &str) -> ServiceId {
    ServiceId::new(value).expect("test service ID should be valid")
}

fn service(name: &str, dependencies: &[&str], enabled: bool) -> Service {
    Service::new(
        id(name),
        name,
        AdapterKind::NativeProcess,
        CommandSpec::new("app", Vec::new()).expect("test command should be valid"),
        None,
        BTreeMap::new(),
        enabled,
        dependencies.iter().map(|value| id(value)).collect(),
    )
    .expect("test service should be valid")
}

fn project(services: Vec<Service>) -> Project {
    Project::new(
        ProjectId::new("orchestrator-test").expect("project ID should be valid"),
        "Orchestrator test",
        std::env::current_dir().expect("current directory should be available"),
        services,
    )
    .expect("test project should be valid")
}

fn options(parallelism: usize) -> StartOptions {
    StartOptions::new(
        parallelism,
        TEST_TIMEOUT,
        DependencyReadiness::ProcessRunning,
    )
    .expect("test startup options should be valid")
}

fn reported_ids(report: &StartReport) -> Vec<&str> {
    report
        .services
        .iter()
        .map(|service| service.service_id.as_str())
        .collect()
}

struct TestOutputSink;

impl ProcessOutputSink for TestOutputSink {
    fn persist<'a>(
        &'a self,
        _project_id: &'a ProjectId,
        _service: &'a Service,
        _output: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

struct TestControl {
    gates: HashMap<String, Semaphore>,
    exits: HashMap<String, watch::Sender<Option<ProcessExit>>>,
    events: mpsc::UnboundedSender<String>,
    failing: HashSet<String>,
    stop_failures: HashMap<String, AtomicUsize>,
    stop_delays_ms: HashMap<String, AtomicU64>,
    stops: Mutex<Vec<String>>,
    active: AtomicUsize,
    peak: AtomicUsize,
    next_identity: AtomicU64,
    healthy: HashMap<String, std::sync::atomic::AtomicBool>,
}

impl TestControl {
    fn release(&self, service_id: &str) {
        self.gates
            .get(service_id)
            .expect("service gate should exist")
            .add_permits(1);
    }
}

struct TestAdapter {
    control: Arc<TestControl>,
}

struct TestRuntime {
    service_id: ServiceId,
    identity: u64,
    exit: watch::Receiver<Option<ProcessExit>>,
}

struct ActiveStart(Arc<TestControl>);

impl Drop for ActiveStart {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ServiceAdapter for TestAdapter {
    type Prepared = ServiceId;
    type Runtime = TestRuntime;

    fn kind(&self) -> AdapterKind {
        AdapterKind::NativeProcess
    }

    async fn validate(&self, _service: &Service) -> Result<(), AdapterError> {
        Ok(())
    }

    async fn prepare(&self, service: &Service) -> Result<ServiceId, AdapterError> {
        Ok(service.id().clone())
    }

    async fn start(&self, service_id: ServiceId) -> Result<TestRuntime, AdapterError> {
        let active = self.control.active.fetch_add(1, Ordering::SeqCst) + 1;
        let _active = ActiveStart(self.control.clone());
        self.control.peak.fetch_max(active, Ordering::SeqCst);
        self.control
            .events
            .send(service_id.as_str().to_owned())
            .expect("test event receiver should remain open");
        self.control
            .gates
            .get(service_id.as_str())
            .expect("service gate should exist")
            .acquire()
            .await
            .expect("service gate should remain open")
            .forget();
        if self.control.failing.contains(service_id.as_str()) {
            return Err(AdapterError::new(
                service_id,
                AdapterOperation::Start,
                AdapterErrorKind::Io,
                "Test startup failed",
                false,
            ));
        }
        let exit = self
            .control
            .exits
            .get(service_id.as_str())
            .expect("service exit channel should exist");
        exit.send_replace(None);
        let exit = exit.subscribe();
        Ok(TestRuntime {
            service_id,
            identity: self.control.next_identity.fetch_add(1, Ordering::SeqCst),
            exit,
        })
    }

    async fn health_check(
        &self,
        runtime: &Self::Runtime,
    ) -> Result<Option<HealthStatus>, AdapterError> {
        Ok(Some(
            if self.control.healthy[runtime.service_id.as_str()].load(Ordering::SeqCst) {
                HealthStatus::Healthy
            } else {
                HealthStatus::Unhealthy("not ready".to_owned())
            },
        ))
    }

    async fn stop(&self, runtime: &TestRuntime, _timeout: Duration) -> Result<(), AdapterError> {
        self.control
            .stops
            .lock()
            .await
            .push(runtime.service_id.as_str().to_owned());
        let delay = self.control.stop_delays_ms[runtime.service_id.as_str()].load(Ordering::SeqCst);
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        if self.control.stop_failures[runtime.service_id.as_str()]
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| {
                remaining.checked_sub(1)
            })
            .is_ok()
        {
            return Err(AdapterError::new(
                runtime.service_id.clone(),
                AdapterOperation::Stop,
                AdapterErrorKind::Io,
                "Test cleanup failed",
                true,
            ));
        }
        let exit = self
            .control
            .exits
            .get(runtime.service_id.as_str())
            .expect("service exit channel should exist");
        if exit.borrow().is_none() {
            exit.send_replace(Some(ProcessExit {
                code: Some(0),
                success: true,
            }));
        }
        Ok(())
    }
}

impl AdapterRuntime for TestRuntime {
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
        let mut exit = self.exit.clone();
        loop {
            if let Some(exit) = exit.borrow().clone() {
                return Ok(exit);
            }
            exit.changed().await.map_err(|_| {
                AdapterError::new(
                    self.service_id.clone(),
                    AdapterOperation::Wait,
                    AdapterErrorKind::Other,
                    "Test exit channel closed",
                    false,
                )
            })?;
        }
    }
}

fn setup(
    services: Vec<Service>,
    failing: &[&str],
) -> (
    Arc<ProjectOrchestrator<TestAdapter>>,
    Arc<TestControl>,
    mpsc::UnboundedReceiver<String>,
) {
    let (events, receiver) = mpsc::unbounded_channel();
    let control = Arc::new(TestControl {
        gates: services
            .iter()
            .map(|service| (service.id().as_str().to_owned(), Semaphore::new(0)))
            .collect(),
        exits: services
            .iter()
            .map(|service| (service.id().as_str().to_owned(), watch::channel(None).0))
            .collect(),
        events,
        failing: failing.iter().map(|id| (*id).to_owned()).collect(),
        stop_failures: services
            .iter()
            .map(|service| (service.id().as_str().to_owned(), AtomicUsize::new(0)))
            .collect(),
        stop_delays_ms: services
            .iter()
            .map(|service| (service.id().as_str().to_owned(), AtomicU64::new(0)))
            .collect(),
        stops: Mutex::new(Vec::new()),
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
        next_identity: AtomicU64::new(1),
        healthy: services
            .iter()
            .map(|service| {
                (
                    service.id().as_str().to_owned(),
                    std::sync::atomic::AtomicBool::new(true),
                )
            })
            .collect(),
    });
    let orchestrator = ProjectOrchestrator::new(
        project(services),
        |_| TestAdapter {
            control: control.clone(),
        },
        Arc::new(TestOutputSink),
    )
    .expect("orchestrator should accept valid project");
    (Arc::new(orchestrator), control, receiver)
}

async fn next_event(events: &mut mpsc::UnboundedReceiver<String>) -> String {
    tokio::time::timeout(TEST_TIMEOUT, events.recv())
        .await
        .expect("startup should make progress")
        .expect("test event sender should remain open")
}

#[test]
fn rejects_invalid_startup_limits() {
    assert!(matches!(
        StartOptions::new(0, TEST_TIMEOUT, DependencyReadiness::ProcessRunning),
        Err(OrchestrationError::InvalidParallelism)
    ));
    for timeout in [Duration::ZERO, Duration::MAX] {
        assert!(matches!(
            StartOptions::new(1, timeout, DependencyReadiness::ProcessRunning),
            Err(OrchestrationError::InvalidStartupTimeout)
        ));
    }
}

#[tokio::test]
async fn starts_selected_services_and_transitive_shared_dependencies_once() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("web", &["api", "worker"], true),
            service("api", &["database"], true),
            service("worker", &["database"], true),
            service("database", &[], true),
            service("unrelated", &[], true),
        ],
        &[],
    );
    for name in ["web", "api", "worker", "database"] {
        control.release(name);
    }
    let report = orchestrator
        .start_selected(
            &[id("web"), id("api"), id("web")],
            options(2),
            &CancellationToken::new(),
        )
        .await
        .expect("selected services and dependencies should start");
    assert_eq!(reported_ids(&report), ["database", "api", "worker", "web"]);
    assert_eq!(next_event(&mut events).await, "database");
    let middle = HashSet::from([next_event(&mut events).await, next_event(&mut events).await]);
    assert_eq!(
        middle,
        HashSet::from(["api".to_owned(), "worker".to_owned()])
    );
    assert_eq!(next_event(&mut events).await, "web");
    assert!(events.try_recv().is_err());
    assert_eq!(
        orchestrator
            .lifecycle(&id("unrelated"))
            .unwrap()
            .state()
            .await,
        ProcessState::Stopped
    );
}

#[tokio::test]
async fn runs_independent_services_within_parallelism_limit_and_refills_slots() {
    let (orchestrator, control, mut events) = setup(
        ["one", "two", "three", "four"]
            .map(|name| service(name, &[], true))
            .to_vec(),
        &[],
    );
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(2), &CancellationToken::new())
            .await
    });
    let first = next_event(&mut events).await;
    let second = next_event(&mut events).await;
    assert_eq!(control.active.load(Ordering::SeqCst), 2);
    assert!(events.try_recv().is_err());
    control.release(&first);
    let third = next_event(&mut events).await;
    assert_eq!(control.active.load(Ordering::SeqCst), 2);
    assert!(events.try_recv().is_err());
    control.release(&second);
    let fourth = next_event(&mut events).await;
    control.release(&third);
    control.release(&fourth);
    let report = tokio::time::timeout(TEST_TIMEOUT, task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(report.services.len(), 4);
    assert_eq!(control.peak.load(Ordering::SeqCst), 2);
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn starts_unblocked_dependent_without_waiting_for_unrelated_startup() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("api", &["database"], true),
            service("database", &[], true),
            service("slow", &[], true),
        ],
        &[],
    );
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(2), &CancellationToken::new())
            .await
    });
    let initial = HashSet::from([next_event(&mut events).await, next_event(&mut events).await]);
    assert_eq!(
        initial,
        HashSet::from(["database".to_owned(), "slow".to_owned()])
    );
    control.release("database");
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(control.active.load(Ordering::SeqCst), 2);
    control.release("api");
    control.release("slow");
    tokio::time::timeout(TEST_TIMEOUT, task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn run_all_skips_disabled_services_and_supports_serial_startup() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("one", &[], true),
            service("two", &[], false),
            service("three", &[], true),
        ],
        &[],
    );
    control.release("one");
    control.release("three");
    let report = orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reported_ids(&report), ["one", "three"]);
    assert_eq!(control.peak.load(Ordering::SeqCst), 1);
    assert_eq!(next_event(&mut events).await, "one");
    assert_eq!(next_event(&mut events).await, "three");
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn empty_selection_and_empty_or_disabled_projects_do_not_start_services() {
    for services in [Vec::new(), vec![service("disabled", &[], false)]] {
        let (orchestrator, _, mut events) = setup(services, &[]);
        assert!(
            orchestrator
                .run_all(options(2), &CancellationToken::new())
                .await
                .unwrap()
                .services
                .is_empty()
        );
        assert!(events.try_recv().is_err());
    }
    let (orchestrator, _, mut events) = setup(vec![service("enabled", &[], true)], &[]);
    assert!(
        orchestrator
            .start_selected(&[], options(2), &CancellationToken::new())
            .await
            .unwrap()
            .services
            .is_empty()
    );
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn rejects_unknown_selected_services_and_disabled_dependencies_before_starting() {
    let (orchestrator, _, mut events) = setup(
        vec![
            service("database", &[], false),
            service("api", &["database"], true),
            service("independent", &[], true),
        ],
        &[],
    );
    assert!(matches!(
        orchestrator.start_selected(&[id("missing")], options(2), &CancellationToken::new()).await,
        Err(OrchestrationError::ServiceNotFound(value)) if value == id("missing")
    ));
    assert!(matches!(
        orchestrator.start_selected(&[id("database")], options(2), &CancellationToken::new()).await,
        Err(OrchestrationError::ServiceDisabled(value)) if value == id("database")
    ));
    assert!(matches!(
        orchestrator.run_all(options(2), &CancellationToken::new()).await,
        Err(OrchestrationError::ServiceDisabled(value)) if value == id("database")
    ));
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn stops_scheduling_after_failure_and_drains_in_flight_starts() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("fail", &[], true),
            service("slow", &[], true),
            service("queued", &[], true),
            service("dependent", &["fail"], true),
        ],
        &["fail"],
    );
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(2), &CancellationToken::new())
            .await
    });
    next_event(&mut events).await;
    next_event(&mut events).await;
    control.release("fail");
    tokio::time::timeout(TEST_TIMEOUT, async {
        while orchestrator.lifecycle(&id("fail")).unwrap().state().await != ProcessState::Failed {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!task.is_finished());
    control.release("slow");
    let error = tokio::time::timeout(TEST_TIMEOUT, task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    let OrchestrationError::StartupFailed {
        started,
        not_started,
        failures,
        cancelled,
        ..
    } = error
    else {
        panic!("startup should report partial failure");
    };
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].service_id, id("slow"));
    assert_eq!(not_started, [id("fail"), id("queued"), id("dependent")]);
    assert!(!cancelled);
    assert!(
        matches!(&failures[..], [ServiceStartFailure::Lifecycle { service_id, source: LifecycleError::Adapter(error) }] if service_id == &id("fail") && error.kind == AdapterErrorKind::Io)
    );
    assert!(events.try_recv().is_err());
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn preserves_all_in_flight_startup_errors() {
    let (orchestrator, control, _events) = setup(
        vec![service("one", &[], true), service("two", &[], true)],
        &["one", "two"],
    );
    control.release("one");
    control.release("two");
    let error = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(error, OrchestrationError::StartupFailed { failures, .. } if failures.len() == 2)
    );
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn does_not_start_dependent_when_dependency_exits_while_queued() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("database", &[], true),
            service("blocker", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    control.release("database");
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await
    });
    assert_eq!(next_event(&mut events).await, "database");
    assert_eq!(next_event(&mut events).await, "blocker");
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
    control.release("blocker");
    let error = tokio::time::timeout(TEST_TIMEOUT, task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(error, OrchestrationError::StartupFailed { failures, .. }
        if matches!(&failures[..], [ServiceStartFailure::DependencyNotRunning {
            service_id, dependency_id, state: ProcessState::Failed,
        }] if service_id == &id("api") && dependency_id == &id("database")))
    );
    assert!(events.try_recv().is_err());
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
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .last_error()
            .await
            .unwrap()
            .kind,
        AdapterErrorKind::DependencyFailed
    );
}

#[tokio::test]
async fn startup_timeout_prevents_dependent_startup() {
    let (orchestrator, _, mut events) = setup(
        vec![
            service("database", &[], true),
            service("api", &["database"], true),
        ],
        &[],
    );
    let options = StartOptions::new(
        2,
        Duration::from_millis(10),
        DependencyReadiness::ProcessRunning,
    )
    .unwrap();
    let error = orchestrator
        .run_all(options, &CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        matches!(error, OrchestrationError::StartupFailed { failures, .. } if matches!(&failures[..], [ServiceStartFailure::Lifecycle { source: LifecycleError::Timeout { phase: "start" }, .. }]))
    );
    assert_eq!(next_event(&mut events).await, "database");
    assert!(events.try_recv().is_err());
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
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .last_error()
            .await
            .unwrap()
            .kind,
        AdapterErrorKind::DependencyFailed
    );
}

#[tokio::test]
async fn cancellation_drains_active_starts_and_leaves_queued_services_stopped() {
    let (orchestrator, control, mut events) = setup(
        ["one", "two", "queued"]
            .map(|name| service(name, &[], true))
            .to_vec(),
        &[],
    );
    let cancellation = CancellationToken::new();
    let task_cancellation = cancellation.clone();
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(2), &task_cancellation)
            .await
    });
    next_event(&mut events).await;
    next_event(&mut events).await;
    cancellation.cancel();
    let error = tokio::time::timeout(TEST_TIMEOUT, task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        error,
        OrchestrationError::StartupFailed {
            cancelled: true,
            ..
        }
    ));
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
    for name in ["one", "two", "queued"] {
        assert_eq!(
            orchestrator.lifecycle(&id(name)).unwrap().state().await,
            ProcessState::Stopped
        );
    }
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn cancels_before_startup_and_while_waiting_for_project_operation() {
    let (orchestrator, control, mut events) = setup(
        vec![service("one", &[], true), service("two", &[], true)],
        &[],
    );
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(matches!(
        orchestrator.run_all(options(1), &cancelled).await,
        Err(OrchestrationError::Cancelled)
    ));
    assert!(events.try_recv().is_err());
    let first_orchestrator = orchestrator.clone();
    let first = tokio::spawn(async move {
        first_orchestrator
            .start_selected(&[id("one")], options(1), &CancellationToken::new())
            .await
    });
    assert_eq!(next_event(&mut events).await, "one");
    let cancellation = CancellationToken::new();
    let second_cancellation = cancellation.clone();
    let second_orchestrator = orchestrator.clone();
    let second = tokio::spawn(async move {
        second_orchestrator
            .start_selected(&[id("two")], options(1), &second_cancellation)
            .await
    });
    tokio::task::yield_now().await;
    cancellation.cancel();
    assert!(matches!(
        tokio::time::timeout(TEST_TIMEOUT, second)
            .await
            .unwrap()
            .unwrap(),
        Err(OrchestrationError::Cancelled)
    ));
    assert!(events.try_recv().is_err());
    control.release("one");
    tokio::time::timeout(TEST_TIMEOUT, first)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn overlapping_requests_reuse_running_processes_without_duplicate_starts() {
    let (orchestrator, control, mut events) = setup(
        vec![
            service("api", &["database"], true),
            service("database", &[], true),
        ],
        &[],
    );
    control.release("database");
    control.release("api");
    let first_cancellation = CancellationToken::new();
    let second_cancellation = CancellationToken::new();
    let selected = [id("api")];
    let (first, second) = tokio::join!(
        orchestrator.run_all(options(1), &first_cancellation),
        orchestrator.start_selected(&selected, options(1), &second_cancellation),
    );
    let first = first.unwrap();
    let second = second.unwrap();
    assert!(
        first
            .services
            .iter()
            .all(|service| !service.already_running)
    );
    assert!(
        second
            .services
            .iter()
            .all(|service| service.already_running)
    );
    for (first, second) in first.services.iter().zip(&second.services) {
        assert_eq!(first.process_identity, second.process_identity);
    }
    assert_eq!(next_event(&mut events).await, "database");
    assert_eq!(next_event(&mut events).await, "api");
    assert!(events.try_recv().is_err());
    assert_eq!(control.peak.load(Ordering::SeqCst), 1);
}

#[test]
fn rejects_mismatched_adapter_before_startup() {
    let ssh = Service::new(
        id("ssh"),
        "SSH",
        AdapterKind::SshTunnel,
        CommandSpec::new("ssh", Vec::new()).unwrap(),
        None,
        BTreeMap::new(),
        true,
        Vec::new(),
    )
    .unwrap();
    let result = ProjectOrchestrator::new(
        project(vec![ssh]),
        |_| NativeProcessAdapter,
        Arc::new(TestOutputSink),
    );
    assert!(
        matches!(result, Err(OrchestrationError::AdapterMismatch { service_id, .. }) if service_id == id("ssh"))
    );
}

#[tokio::test]
async fn starts_native_dependency_chain_and_persists_each_services_output() {
    let directory =
        std::env::temp_dir().join(format!("devdeck-orchestration-logs-{}", std::process::id()));
    let store = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
    let services = [("api", vec![id("database")]), ("database", Vec::new())]
        .into_iter()
        .map(|(name, dependencies)| {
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
                BTreeMap::from([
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
                        EnvironmentValue::Literal("10000".to_owned()),
                    ),
                ]),
                true,
                dependencies,
            )
            .unwrap()
        })
        .collect();
    let orchestrator =
        ProjectOrchestrator::new(project(services), |_| NativeProcessAdapter, store).unwrap();
    let report = orchestrator
        .run_all(options(2), &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reported_ids(&report), ["database", "api"]);
    assert_ne!(
        report.services[0].process_identity,
        report.services[1].process_identity
    );
    for service in &report.services {
        assert!(service.process_identity.process_id.is_some());
        let lifecycle = orchestrator.lifecycle(&service.service_id).unwrap();
        let mut output = Vec::new();
        tokio::time::timeout(TEST_TIMEOUT, async {
            while !output
                .windows(b"stdout marker\n".len())
                .any(|bytes| bytes == b"stdout marker\n")
                || !output
                    .windows(b"stderr marker\n".len())
                    .any(|bytes| bytes == b"stderr marker\n")
            {
                output.extend(
                    lifecycle
                        .next_output()
                        .await
                        .expect("native service should emit markers")
                        .bytes,
                );
            }
        })
        .await
        .expect("native output should reach lifecycle");
    }
    for service in report.services.iter().rev() {
        let lifecycle = orchestrator.lifecycle(&service.service_id).unwrap();
        lifecycle
            .stop(TEST_TIMEOUT)
            .await
            .expect("native service should stop");
        tokio::time::timeout(TEST_TIMEOUT, async {
            while lifecycle.next_output().await.is_some() {}
        })
        .await
        .expect("output capture should finish");
        assert_eq!(lifecycle.last_output_error().await, None);
    }
    let mut files = tokio::fs::read_dir(&directory).await.unwrap();
    let mut logged_services = HashSet::new();
    while let Some(file) = files.next_entry().await.unwrap() {
        let content = tokio::fs::read_to_string(file.path()).await.unwrap();
        assert!(content.contains("stdout marker\\n"));
        assert!(content.contains("stderr marker\\n"));
        for line in content.lines() {
            let entry: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(entry["projectId"], "orchestrator-test");
            logged_services.insert(entry["serviceId"].as_str().unwrap().to_owned());
        }
    }
    assert_eq!(
        logged_services,
        HashSet::from(["api".to_owned(), "database".to_owned()])
    );
    drop(files);
    tokio::fs::remove_dir_all(directory).await.unwrap();
}
