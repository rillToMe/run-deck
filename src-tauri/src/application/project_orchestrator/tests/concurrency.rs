use super::*;

async fn poll_pending<F: Future>(mut future: Pin<&mut F>) {
    std::future::poll_fn(|context| {
        assert!(future.as_mut().poll(context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn orchestrated_start_reuses_a_concurrent_direct_start_after_waiting_for_lifecycle_lock() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    let cancellation = CancellationToken::new();
    let lifecycle = orchestrator.lifecycle(&id("api")).unwrap();
    let mut direct = Box::pin(lifecycle.start(TEST_TIMEOUT, &cancellation));
    poll_pending(direct.as_mut()).await;
    assert_eq!(next_event(&mut events).await, "api");
    let mut managed = Box::pin(start_service(
        id("api"),
        orchestrator.services[&id("api")].lifecycle.clone(),
        Vec::new(),
        options(1),
        &cancellation,
    ));
    poll_pending(managed.as_mut()).await;
    control.release("api");
    let (identity, started) = tokio::join!(direct, managed);
    let identity = identity.unwrap();
    let started = started.unwrap();
    assert!(started.already_running);
    assert_eq!(started.process_identity, identity);
    assert_eq!(control.next_identity.load(Ordering::SeqCst), 2);
    assert!(events.try_recv().is_err());
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    orchestrator.shutdown_supervision().await.unwrap();
}

#[derive(Clone, Copy)]
enum Request {
    Start,
    Stop,
    Restart,
}

async fn request(
    orchestrator: &ProjectOrchestrator<TestAdapter>,
    request: Request,
) -> Result<(), OrchestrationError> {
    let cancellation = CancellationToken::new();
    match request {
        Request::Start => orchestrator
            .run_all(options(1), &cancellation)
            .await
            .map(|_| ()),
        Request::Stop => orchestrator
            .stop_all(TEST_TIMEOUT, &cancellation)
            .await
            .map(|_| ()),
        Request::Restart => orchestrator
            .restart_selected(&[id("api")], options(1), &cancellation)
            .await
            .map(|_| ()),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_start_stop_restart_requests_follow_project_lock_order() {
    use Request::{Restart, Start, Stop};

    for order in [
        [Start, Stop, Restart],
        [Start, Restart, Stop],
        [Stop, Start, Restart],
        [Stop, Restart, Start],
        [Restart, Start, Stop],
        [Restart, Stop, Start],
    ] {
        let (orchestrator, control, _events) = setup(vec![service("api", &[], true)], &[]);
        control.gates["api"].add_permits(16);
        let operation = orchestrator.operation.lock().await;
        let mut first = Box::pin(request(&orchestrator, order[0]));
        let mut second = Box::pin(request(&orchestrator, order[1]));
        let mut third = Box::pin(request(&orchestrator, order[2]));
        poll_pending(first.as_mut()).await;
        poll_pending(second.as_mut()).await;
        poll_pending(third.as_mut()).await;
        assert_eq!(control.next_identity.load(Ordering::SeqCst), 1);
        drop(operation);
        let (first, second, third) = tokio::join!(first, second, third);
        first.unwrap();
        second.unwrap();
        third.unwrap();
        let mut running = false;
        let mut starts = 0;
        let mut stops = 0;
        for request in order {
            match request {
                Start => {
                    if !running {
                        starts += 1;
                    }
                    running = true;
                }
                Stop => {
                    if running {
                        stops += 1;
                    }
                    running = false;
                }
                Restart => {
                    if running {
                        stops += 1;
                    }
                    starts += 1;
                    running = true;
                }
            }
        }
        assert_eq!(control.next_identity.load(Ordering::SeqCst), starts + 1);
        assert_eq!(control.stops.lock().await.len(), stops);
        assert_eq!(
            orchestrator.lifecycle(&id("api")).unwrap().state().await,
            if running {
                ProcessState::Running
            } else {
                ProcessState::Stopped
            }
        );
        assert_eq!(control.peak.load(Ordering::SeqCst), 1);
        orchestrator
            .stop_all(TEST_TIMEOUT, &CancellationToken::new())
            .await
            .unwrap();
        orchestrator.shutdown_supervision().await.unwrap();
    }
}

#[tokio::test]
async fn cancelled_queued_restart_does_not_stop_or_replace_running_process() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    control.release("api");
    let report = orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    let operation = orchestrator.operation.lock().await;
    let cancellation = CancellationToken::new();
    let selected = [id("api")];
    let mut restart = Box::pin(orchestrator.restart_selected(&selected, options(1), &cancellation));
    poll_pending(restart.as_mut()).await;
    cancellation.cancel();
    assert!(matches!(restart.await, Err(OrchestrationError::Cancelled)));
    assert!(control.stops.lock().await.is_empty());
    assert_eq!(
        orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .process_identity()
            .await,
        Some(report.services[0].process_identity.clone())
    );
    drop(operation);
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn queued_stop_retries_failed_restart_cleanup_without_spawning_a_replacement() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    control.gates["api"].add_permits(16);
    orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    control.stop_failures["api"].store(1, Ordering::SeqCst);
    let operation = orchestrator.operation.lock().await;
    let mut restart = Box::pin(request(&orchestrator, Request::Restart));
    let mut stop = Box::pin(request(&orchestrator, Request::Stop));
    poll_pending(restart.as_mut()).await;
    poll_pending(stop.as_mut()).await;
    drop(operation);
    let (restarted, stopped) = tokio::join!(restart, stop);
    assert!(matches!(
        restarted,
        Err(OrchestrationError::RestartFailed { .. })
    ));
    stopped.unwrap();
    assert_eq!(control.next_identity.load(Ordering::SeqCst), 2);
    assert_eq!(*control.stops.lock().await, ["api", "api"]);
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Stopped
    );
    assert!(events.try_recv().is_err());
    orchestrator.shutdown_supervision().await.unwrap();
}

#[tokio::test]
async fn automatic_restart_holds_lifecycle_lock_across_cleanup_and_replacement() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    control.release("api");
    let before = orchestrator
        .run_all(options(1), &CancellationToken::new())
        .await
        .unwrap();
    next_event(&mut events).await;
    orchestrator.shutdown_supervision().await.unwrap();
    control.exits["api"].send_replace(Some(ProcessExit {
        code: Some(17),
        success: false,
    }));
    recovery::wait_for_state(&orchestrator, "api", ProcessState::Failed).await;
    control.stop_delays_ms["api"].store(100, Ordering::SeqCst);
    let stamp = orchestrator
        .lifecycle(&id("api"))
        .unwrap()
        .restart_stamp()
        .await;
    let task_orchestrator = orchestrator.clone();
    let restart = tokio::spawn(async move {
        task_orchestrator
            .lifecycle(&id("api"))
            .unwrap()
            .restart_after_failure(TEST_TIMEOUT, TEST_TIMEOUT, &CancellationToken::new(), stamp)
            .await
    });
    tokio::time::timeout(TEST_TIMEOUT, async {
        while control.stops.lock().await.is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let lifecycle = orchestrator.lifecycle(&id("api")).unwrap();
    let mut stop = Box::pin(lifecycle.stop(TEST_TIMEOUT));
    poll_pending(stop.as_mut()).await;
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(*control.stops.lock().await, ["api"]);
    assert_eq!(lifecycle.state().await, ProcessState::Starting);
    control.stop_delays_ms["api"].store(0, Ordering::SeqCst);
    control.release("api");
    let (restarted, stopped) = tokio::join!(restart, stop);
    let identity = restarted.unwrap().unwrap();
    stopped.unwrap();
    assert_ne!(identity, before.services[0].process_identity);
    assert_eq!(*control.stops.lock().await, ["api", "api"]);
    assert_eq!(lifecycle.state().await, ProcessState::Stopped);
}

#[tokio::test]
async fn aborted_run_all_releases_lifecycle_lock_for_the_next_start() {
    let (orchestrator, control, mut events) = setup(vec![service("api", &[], true)], &[]);
    let task_orchestrator = orchestrator.clone();
    let task = tokio::spawn(async move {
        task_orchestrator
            .run_all(options(1), &CancellationToken::new())
            .await
    });
    assert_eq!(next_event(&mut events).await, "api");
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    control.release("api");
    let report = tokio::time::timeout(
        TEST_TIMEOUT,
        orchestrator.run_all(options(1), &CancellationToken::new()),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!report.services[0].already_running);
    assert_eq!(next_event(&mut events).await, "api");
    assert_eq!(control.next_identity.load(Ordering::SeqCst), 2);
    assert_eq!(control.active.load(Ordering::SeqCst), 0);
    assert_eq!(
        orchestrator.lifecycle(&id("api")).unwrap().state().await,
        ProcessState::Running
    );
    orchestrator
        .stop_all(TEST_TIMEOUT, &CancellationToken::new())
        .await
        .unwrap();
    orchestrator.shutdown_supervision().await.unwrap();
}
