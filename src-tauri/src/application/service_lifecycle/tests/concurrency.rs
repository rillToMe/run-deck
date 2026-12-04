use super::*;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

async fn poll_pending<F: Future>(mut future: Pin<&mut F>) {
    std::future::poll_fn(|context| {
        assert!(future.as_mut().poll(context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn cancelled_start_leaves_operation_queue_before_active_operation_finishes() {
    let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
    let cancellation = CancellationToken::new();
    let operation = lifecycle.operation.lock().await;
    let mut start = Box::pin(lifecycle.start(TEST_TIMEOUT, &cancellation));
    poll_pending(start.as_mut()).await;
    cancellation.cancel();
    let result = tokio::time::timeout(Duration::from_millis(100), start).await;
    drop(operation);
    assert_eq!(result, Ok(Err(LifecycleError::Cancelled)));
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
}

#[tokio::test]
async fn interrupted_start_can_be_stopped_without_an_invalid_transition() {
    let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
    let cancellation = CancellationToken::new();
    let mut start = Box::pin(lifecycle.start(TEST_TIMEOUT, &cancellation));
    poll_pending(start.as_mut()).await;
    assert_eq!(lifecycle.state().await, ProcessState::Starting);
    drop(start);
    assert_eq!(lifecycle.state().await, ProcessState::Failed);
    assert!(lifecycle.last_error().await.unwrap().retryable);
    lifecycle.stop(TEST_TIMEOUT).await.unwrap();
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
}

#[tokio::test]
async fn interrupted_stop_keeps_runtime_and_allows_queued_cleanup_retry() {
    let (exit_sender, _exit_receiver) = watch::channel(None);
    let stop_attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let lifecycle = ServiceLifecycle::new(
        helper_service(BTreeMap::new()),
        RetryStopAdapter {
            exit_sender,
            stop_attempts: stop_attempts.clone(),
        },
    );
    let identity = lifecycle
        .start(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    let mut stop = Box::pin(lifecycle.stop(TEST_TIMEOUT));
    std::future::poll_fn(|context| {
        assert!(stop.as_mut().poll(context).is_pending());
        if stop_attempts.load(Ordering::SeqCst) > 0 {
            std::task::Poll::Ready(())
        } else {
            context.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
    assert_eq!(lifecycle.state().await, ProcessState::Stopping);
    let mut retry = Box::pin(lifecycle.stop(TEST_TIMEOUT));
    poll_pending(retry.as_mut()).await;
    drop(stop);
    assert_eq!(lifecycle.state().await, ProcessState::Failed);
    assert_eq!(lifecycle.process_identity().await, Some(identity));
    assert!(lifecycle.runtime_info().await.is_some());
    retry.await.unwrap();
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
}

#[tokio::test]
async fn operation_lock_timeout_does_not_change_active_service_or_stop_revision() {
    let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
    let active_cancellation = CancellationToken::new();
    let mut active = Box::pin(lifecycle.start(TEST_TIMEOUT, &active_cancellation));
    poll_pending(active.as_mut()).await;
    let cancellation = CancellationToken::new();
    let (started, stopped) = tokio::join!(
        lifecycle.start(Duration::from_millis(10), &cancellation),
        lifecycle.stop(Duration::from_millis(10)),
    );
    for result in [started.map(|_| ()), stopped] {
        assert_eq!(
            result,
            Err(LifecycleError::Timeout {
                phase: "operation lock"
            })
        );
    }
    assert_eq!(lifecycle.state().await, ProcessState::Starting);
    assert_eq!(lifecycle.restart_stamp().await, (1, 0));
    assert_eq!(lifecycle.last_error().await, None);
    active_cancellation.cancel();
    assert_eq!(active.await, Err(LifecycleError::Cancelled));
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
}

#[tokio::test]
async fn invalid_timeouts_leave_lifecycle_unchanged() {
    let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
    for timeout in [Duration::ZERO, Duration::MAX] {
        assert_eq!(
            lifecycle.start(timeout, &CancellationToken::new()).await,
            Err(LifecycleError::InvalidTimeout)
        );
        assert_eq!(
            lifecycle.stop(timeout).await,
            Err(LifecycleError::InvalidTimeout)
        );
    }
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    assert_eq!(lifecycle.restart_stamp().await, (0, 0));
}

#[tokio::test]
async fn stale_restart_does_not_clean_up_a_newer_failed_generation() {
    let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
    let cancellation = CancellationToken::new();
    assert!(
        lifecycle
            .start(Duration::from_millis(10), &cancellation)
            .await
            .is_err()
    );
    let stale = lifecycle.restart_stamp().await;
    assert!(
        lifecycle
            .start(Duration::from_millis(10), &cancellation)
            .await
            .is_err()
    );
    let current = lifecycle.restart_stamp().await;
    assert_ne!(stale.0, current.0);
    assert_eq!(stale.1, current.1);
    let error = lifecycle.last_error().await;
    assert_eq!(
        lifecycle
            .restart_after_failure(TEST_TIMEOUT, TEST_TIMEOUT, &cancellation, stale)
            .await,
        Err(LifecycleError::Cancelled)
    );
    assert_eq!(lifecycle.restart_stamp().await, current);
    assert_eq!(lifecycle.state().await, ProcessState::Failed);
    assert_eq!(lifecycle.last_error().await, error);
}

struct GatedNativeAdapter {
    gate: Arc<tokio::sync::Semaphore>,
    starting: Arc<Notify>,
}

impl ServiceAdapter for GatedNativeAdapter {
    type Prepared = <NativeProcessAdapter as ServiceAdapter>::Prepared;
    type Runtime = <NativeProcessAdapter as ServiceAdapter>::Runtime;

    fn kind(&self) -> AdapterKind {
        AdapterKind::NativeProcess
    }

    async fn validate(&self, service: &Service) -> Result<(), AdapterError> {
        NativeProcessAdapter.validate(service).await
    }

    async fn prepare(&self, service: &Service) -> Result<Self::Prepared, AdapterError> {
        NativeProcessAdapter.prepare(service).await
    }

    async fn start(&self, prepared: Self::Prepared) -> Result<Self::Runtime, AdapterError> {
        self.starting.notify_one();
        self.gate.acquire().await.unwrap().forget();
        NativeProcessAdapter.start(prepared).await
    }

    async fn health_check(
        &self,
        runtime: &Self::Runtime,
    ) -> Result<Option<HealthStatus>, AdapterError> {
        NativeProcessAdapter.health_check(runtime).await
    }

    async fn stop(&self, runtime: &Self::Runtime, timeout: Duration) -> Result<(), AdapterError> {
        NativeProcessAdapter.stop(runtime, timeout).await
    }
}

#[tokio::test]
async fn abort_after_native_spawn_retains_runtime_for_cleanup_and_rejects_duplicate_start() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let starting = Arc::new(Notify::new());
    let lifecycle = Arc::new(ServiceLifecycle::new(
        helper_service(BTreeMap::from([
            marker("DEVDECK_PROCESS_TEST_CHILD"),
            marker("DEVDECK_PROCESS_TEST_HOLD"),
        ])),
        GatedNativeAdapter {
            gate: gate.clone(),
            starting: starting.clone(),
        },
    ));
    let task_lifecycle = lifecycle.clone();
    let task = tokio::spawn(async move {
        task_lifecycle
            .start(TEST_TIMEOUT, &CancellationToken::new())
            .await
    });
    tokio::time::timeout(TEST_TIMEOUT, starting.notified())
        .await
        .unwrap();
    let capture = lifecycle.output_task.lock().await;
    gate.add_permits(1);
    wait_for_state(&lifecycle, ProcessState::Running).await;
    let identity = lifecycle.process_identity().await.unwrap();
    assert!(identity.process_id.is_some());
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert_eq!(lifecycle.state().await, ProcessState::Failed);
    assert_eq!(lifecycle.process_identity().await, Some(identity));
    assert!(lifecycle.runtime_info().await.is_some());
    assert_eq!(
        lifecycle
            .start(TEST_TIMEOUT, &CancellationToken::new())
            .await,
        Err(LifecycleError::ProcessStillManaged)
    );
    drop(capture);
    lifecycle.stop(TEST_TIMEOUT).await.unwrap();
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    assert!(lifecycle.last_exit().await.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_start_stop_start_confirms_old_exit_before_replacing_process() {
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let lifecycle = ServiceLifecycle::new(
        helper_service(BTreeMap::from([
            marker("DEVDECK_PROCESS_TEST_CHILD"),
            marker("DEVDECK_PROCESS_TEST_HOLD"),
        ])),
        GatedNativeAdapter {
            gate: gate.clone(),
            starting: Arc::new(Notify::new()),
        },
    );
    let cancellation = CancellationToken::new();
    let mut first = Box::pin(lifecycle.start(TEST_TIMEOUT, &cancellation));
    poll_pending(first.as_mut()).await;
    let mut stop = Box::pin(lifecycle.stop(TEST_TIMEOUT));
    poll_pending(stop.as_mut()).await;
    let mut second = Box::pin(lifecycle.start(TEST_TIMEOUT, &cancellation));
    poll_pending(second.as_mut()).await;
    gate.add_permits(2);
    let (first, stopped, second) = tokio::join!(first, stop, second);
    let first = first.unwrap();
    stopped.unwrap();
    let second = second.unwrap();
    assert_ne!(first.instance_id, second.instance_id);
    assert_eq!(lifecycle.state().await, ProcessState::Running);
    assert_eq!(lifecycle.process_identity().await, Some(second));
    assert_eq!(lifecycle.last_exit().await, None);
    tokio::task::yield_now().await;
    assert_eq!(lifecycle.state().await, ProcessState::Running);
    lifecycle.stop(TEST_TIMEOUT).await.unwrap();
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    assert!(lifecycle.last_exit().await.is_some());
}
