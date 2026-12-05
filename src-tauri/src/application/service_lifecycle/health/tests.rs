use super::*;
use crate::domain::{AdapterKind, AdapterRuntime, CommandSpec, HealthProbe, RuntimeInfo};
use std::{collections::BTreeMap, sync::atomic::AtomicUsize};

#[derive(Default)]
struct Control {
    mode: AtomicUsize,
    calls: AtomicUsize,
    active: AtomicUsize,
}

struct ActiveProbe<'a>(&'a AtomicUsize);

impl Drop for ActiveProbe<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
struct Adapter(Arc<Control>);
struct Runtime {
    exit: watch::Sender<Option<ProcessExit>>,
}
impl AdapterRuntime for Runtime {
    fn runtime_info(&self) -> RuntimeInfo {
        RuntimeInfo {
            process_id: None,
            process_identity: Some(ProcessIdentity {
                instance_id: 1,
                process_id: None,
            }),
            endpoints: Vec::new(),
            exit_code: None,
        }
    }
    async fn wait_for_exit(&self) -> Result<ProcessExit, AdapterError> {
        let mut receiver = self.exit.subscribe();
        loop {
            if let Some(exit) = receiver.borrow_and_update().clone() {
                return Ok(exit);
            }
            receiver.changed().await.expect("exit channel");
        }
    }
}
impl ServiceAdapter for Adapter {
    type Prepared = ();
    type Runtime = Runtime;
    fn kind(&self) -> AdapterKind {
        AdapterKind::NativeProcess
    }
    async fn validate(&self, _: &Service) -> Result<(), AdapterError> {
        Ok(())
    }
    async fn prepare(&self, _: &Service) -> Result<(), AdapterError> {
        Ok(())
    }
    async fn start(&self, _: ()) -> Result<Runtime, AdapterError> {
        Ok(Runtime {
            exit: watch::channel(None).0,
        })
    }
    async fn health_check(&self, _: &Runtime) -> Result<Option<HealthStatus>, AdapterError> {
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        self.0.active.fetch_add(1, Ordering::SeqCst);
        let _active = ActiveProbe(&self.0.active);
        match self.0.mode.load(Ordering::SeqCst) {
            0 => Ok(Some(HealthStatus::Healthy)),
            1 => Ok(Some(HealthStatus::Unhealthy(
                "private internal value".to_owned(),
            ))),
            _ => std::future::pending().await,
        }
    }
    async fn stop(&self, runtime: &Runtime, _: Duration) -> Result<(), AdapterError> {
        assert_eq!(self.0.active.load(Ordering::SeqCst), 0);
        runtime.exit.send_replace(Some(ProcessExit {
            code: Some(0),
            success: true,
        }));
        Ok(())
    }
}

fn setup(mode: usize, configured: bool) -> (ServiceLifecycle<Adapter>, Arc<Control>) {
    let control = Arc::new(Control::default());
    control.mode.store(mode, Ordering::SeqCst);
    let service = Service::new(
        ServiceId::new("api").expect("ID"),
        "API",
        AdapterKind::NativeProcess,
        CommandSpec::new("app", vec![]).expect("command"),
        None,
        BTreeMap::new(),
        true,
        vec![],
    )
    .expect("service")
    .with_health_check(configured.then_some(HealthCheck {
        probe: HealthProbe::ProcessAlive {},
        interval_ms: 100,
        timeout_ms: 30,
        retries: 1,
    }))
    .expect("check");
    (
        ServiceLifecycle::new(service, Adapter(control.clone())),
        control,
    )
}

async fn wait_state(lifecycle: &ServiceLifecycle<Adapter>, expected: HealthState) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if lifecycle.snapshot().health.state == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("health state");
}

#[tokio::test]
async fn failures_degrade_then_become_unhealthy_and_success_recovers_without_stopping_process() {
    let (lifecycle, control) = setup(1, true);
    lifecycle
        .start(Duration::from_secs(1), &CancellationToken::new())
        .await
        .expect("start");
    wait_state(&lifecycle, HealthState::Degraded).await;
    wait_state(&lifecycle, HealthState::Unhealthy).await;
    assert_eq!(
        lifecycle.snapshot().health.issue,
        Some(HealthIssue::CheckFailed)
    );
    assert_eq!(lifecycle.state().await, ProcessState::Running);
    control.mode.store(0, Ordering::SeqCst);
    wait_state(&lifecycle, HealthState::Healthy).await;
    assert_eq!(lifecycle.snapshot().health.consecutive_failures, 0);
    lifecycle.stop(Duration::from_secs(1)).await.expect("stop");
    assert_eq!(lifecycle.snapshot().health, HealthSnapshot::default());
}

#[tokio::test]
async fn hanging_probe_times_out_and_stop_cancels_monitor_before_adapter_cleanup() {
    let (lifecycle, control) = setup(2, true);
    lifecycle
        .start(Duration::from_secs(1), &CancellationToken::new())
        .await
        .expect("start");
    wait_state(&lifecycle, HealthState::Unhealthy).await;
    assert_eq!(
        lifecycle.snapshot().health.issue,
        Some(HealthIssue::Timeout)
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while control.active.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("probe must be in flight before stopping");
    lifecycle
        .stop(Duration::from_millis(100))
        .await
        .expect("stop must cancel probe");
    let calls = control.calls.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(control.calls.load(Ordering::SeqCst), calls);
    control.mode.store(0, Ordering::SeqCst);
    lifecycle
        .start(Duration::from_secs(1), &CancellationToken::new())
        .await
        .expect("restart");
    wait_state(&lifecycle, HealthState::Healthy).await;
    lifecycle.stop(Duration::from_secs(1)).await.expect("stop");
}

#[tokio::test]
async fn unexpected_exit_cancels_probe_and_resets_health() {
    let (lifecycle, control) = setup(0, true);
    lifecycle
        .start(Duration::from_secs(1), &CancellationToken::new())
        .await
        .expect("start");
    wait_state(&lifecycle, HealthState::Healthy).await;
    lifecycle
        .status()
        .runtime
        .as_ref()
        .expect("runtime")
        .exit
        .send_replace(Some(ProcessExit {
            code: Some(17),
            success: false,
        }));
    wait_state(&lifecycle, HealthState::Unknown).await;
    assert_eq!(lifecycle.state().await, ProcessState::Failed);
    assert_eq!(lifecycle.snapshot().health, HealthSnapshot::default());
    let calls = control.calls.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(control.calls.load(Ordering::SeqCst), calls);
    lifecycle
        .stop(Duration::from_secs(1))
        .await
        .expect("cleanup");
}

#[tokio::test]
async fn unconfigured_running_service_keeps_unknown_health_and_exit_monitor() {
    let (lifecycle, control) = setup(0, false);
    lifecycle
        .start(Duration::from_secs(1), &CancellationToken::new())
        .await
        .expect("start");
    assert_eq!(lifecycle.snapshot().health, HealthSnapshot::default());
    assert_eq!(control.calls.load(Ordering::SeqCst), 0);
    lifecycle.stop(Duration::from_secs(1)).await.expect("stop");
}
