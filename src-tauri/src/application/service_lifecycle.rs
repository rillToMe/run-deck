use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex as StdMutex, MutexGuard as StdMutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use thiserror::Error;
use tokio::{
    sync::{Mutex, Notify, mpsc, watch},
    task::JoinHandle,
    time::Instant,
};

mod health;
mod readiness;

use crate::domain::{
    AdapterError, AdapterErrorKind, AdapterOperation, AdapterRuntime, ProcessExit, ProcessIdentity,
    ProcessOutput, ProcessState, ProjectId, RuntimeInfo, Service, ServiceAdapter, ServiceId,
};

pub trait ProcessOutputSink: Send + Sync {
    fn begin_capture<'a>(
        &'a self,
        _project_id: &'a ProjectId,
        _service: &'a Service,
    ) -> Option<Box<dyn ProcessOutputCapture + 'a>> {
        None
    }

    fn persist<'a>(
        &'a self,
        project_id: &'a ProjectId,
        service: &'a Service,
        output: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
}

pub trait ProcessOutputCapture: Send {
    fn output_lost(&mut self, bytes: u64);

    fn persist<'a>(
        &'a mut self,
        output: &'a ProcessOutput,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

    fn finish(&mut self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
}

const LIFECYCLE_OUTPUT_CAPACITY: usize = 128;

#[derive(Clone)]
pub struct CancellationToken {
    sender: watch::Sender<bool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        let (sender, _) = watch::channel(false);
        Self { sender }
    }

    pub fn cancel(&self) {
        self.sender.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.sender.borrow()
    }

    pub(super) async fn cancelled(&self) {
        let mut receiver = self.sender.subscribe();
        loop {
            if *receiver.borrow() {
                return;
            }
            if receiver.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum LifecycleError {
    #[error("Cannot transition service from {from:?} to {to:?}")]
    InvalidTransition {
        from: ProcessState,
        to: ProcessState,
    },
    #[error("A process is still managed for this service")]
    ProcessStillManaged,
    #[error("Service process identity is unavailable")]
    ProcessIdentityUnavailable,
    #[error("Service operation timed out during {phase}")]
    Timeout { phase: &'static str },
    #[error("Service timeout must be positive and representable")]
    InvalidTimeout,
    #[error("Service operation was cancelled")]
    Cancelled,
    #[error("Service process monitor failed")]
    MonitorFailed,
    #[error("Output capture task failed: {message}")]
    OutputCaptureFailed { message: String },
    #[error(transparent)]
    Adapter(#[from] AdapterError),
}

#[derive(Clone, Debug)]
pub(super) enum LifecycleEventKind {
    StartupFailed,
    Exited { success: bool },
}

#[derive(Clone, Debug)]
pub(super) struct LifecycleEvent {
    pub sequence: u64,
    pub generation: u64,
    pub stop_revision: u64,
    pub kind: LifecycleEventKind,
    pub error: Option<AdapterError>,
}

struct LifecycleStatus<R> {
    health: crate::domain::HealthSnapshot,
    state: ProcessState,
    generation: u64,
    stop_revision: u64,
    identity: Option<ProcessIdentity>,
    runtime: Option<Arc<R>>,
    monitor: Option<JoinHandle<()>>,
    last_exit: Option<ProcessExit>,
    last_error: Option<AdapterError>,
    event: Option<LifecycleEvent>,
    notifications: Arc<Notify>,
    changes: watch::Sender<u64>,
}

pub(crate) struct LifecycleSnapshot {
    pub health: crate::domain::HealthSnapshot,
    pub readiness: crate::domain::ReadinessState,
    pub state: ProcessState,
    pub identity: Option<ProcessIdentity>,
    pub last_exit: Option<ProcessExit>,
    pub last_error: Option<AdapterError>,
    pub cleanup_required: bool,
}

struct LifecycleTransition<'a, R> {
    status: &'a StdMutex<LifecycleStatus<R>>,
    service_id: &'a ServiceId,
    operation: AdapterOperation,
    completed: bool,
}

impl<R> Drop for LifecycleTransition<'_, R> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(
            status.state,
            ProcessState::Starting | ProcessState::Stopping
        ) && !(self.operation == AdapterOperation::Start
            && status.state == ProcessState::Running)
        {
            return;
        }
        let message = match status.transition(ProcessState::Failed) {
            Ok(()) => format!("Service {:?} operation was interrupted", self.operation),
            Err(error) => error.to_string(),
        };
        status.last_error = Some(AdapterError::new(
            self.service_id.clone(),
            self.operation.clone(),
            AdapterErrorKind::Other,
            message,
            true,
        ));
        status.changed();
    }
}

impl<R> LifecycleStatus<R> {
    fn readiness(&self, policy: crate::domain::ReadinessPolicy) -> crate::domain::ReadinessState {
        let readiness = policy.evaluate(self.state, &self.health);
        if readiness == crate::domain::ReadinessState::Waiting
            && self
                .last_error
                .as_ref()
                .is_some_and(|error| error.kind == AdapterErrorKind::ReadinessTimeout)
        {
            crate::domain::ReadinessState::NotReady
        } else {
            readiness
        }
    }

    fn changed(&self) {
        self.notifications.notify_one();
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }
    fn publish(&mut self, kind: LifecycleEventKind) {
        let sequence = self
            .event
            .as_ref()
            .map_or(1, |event| event.sequence.wrapping_add(1));
        self.event = Some(LifecycleEvent {
            sequence,
            generation: self.generation,
            stop_revision: self.stop_revision,
            kind,
            error: self.last_error.clone(),
        });
        self.changed();
    }

    fn transition(&mut self, next: ProcessState) -> Result<(), LifecycleError> {
        if !self.state.can_transition_to(next) {
            return Err(LifecycleError::InvalidTransition {
                from: self.state,
                to: next,
            });
        }
        self.state = next;
        if next != ProcessState::Running {
            self.health = crate::domain::HealthSnapshot::default();
        }
        self.changed();
        Ok(())
    }
}

pub struct ServiceLifecycle<A: ServiceAdapter> {
    adapter: Arc<A>,
    service: Service,
    project_id: Option<ProjectId>,
    output_sink: Option<Arc<dyn ProcessOutputSink>>,
    operation: Mutex<()>,
    status: Arc<StdMutex<LifecycleStatus<A::Runtime>>>,
    monitor_shutdown: CancellationToken,
    output_shutdown: CancellationToken,
    output_receiver: Mutex<mpsc::Receiver<ProcessOutput>>,
    output_task: Mutex<Option<JoinHandle<()>>>,
    output_error: Arc<Mutex<Option<String>>>,
    dropped_forwarded_output_bytes: Arc<AtomicU64>,
}

impl<A: ServiceAdapter + 'static> ServiceLifecycle<A> {
    pub fn new(service: Service, adapter: A) -> Self {
        Self::with_output_sink_inner(
            service,
            adapter,
            None,
            None,
            Arc::new(Notify::new()),
            watch::channel(0).0,
        )
    }

    pub fn with_output_sink(
        project_id: ProjectId,
        service: Service,
        adapter: A,
        output_sink: Arc<dyn ProcessOutputSink>,
    ) -> Self {
        Self::with_notifications(
            project_id,
            service,
            adapter,
            output_sink,
            Arc::new(Notify::new()),
            watch::channel(0).0,
        )
    }

    pub(super) fn with_notifications(
        project_id: ProjectId,
        service: Service,
        adapter: A,
        output_sink: Arc<dyn ProcessOutputSink>,
        notifications: Arc<Notify>,
        changes: watch::Sender<u64>,
    ) -> Self {
        Self::with_output_sink_inner(
            service,
            adapter,
            Some(project_id),
            Some(output_sink),
            notifications,
            changes,
        )
    }

    fn with_output_sink_inner(
        service: Service,
        adapter: A,
        project_id: Option<ProjectId>,
        output_sink: Option<Arc<dyn ProcessOutputSink>>,
        notifications: Arc<Notify>,
        changes: watch::Sender<u64>,
    ) -> Self {
        let (_, output_receiver) = mpsc::channel(1);
        Self {
            adapter: Arc::new(adapter),
            service,
            project_id,
            output_sink,
            operation: Mutex::new(()),
            status: Arc::new(StdMutex::new(LifecycleStatus {
                health: crate::domain::HealthSnapshot::default(),
                state: ProcessState::Stopped,
                generation: 0,
                stop_revision: 0,
                identity: None,
                runtime: None,
                monitor: None,
                last_exit: None,
                last_error: None,
                event: None,
                notifications,
                changes,
            })),
            monitor_shutdown: CancellationToken::new(),
            output_shutdown: CancellationToken::new(),
            output_receiver: Mutex::new(output_receiver),
            output_task: Mutex::new(None),
            output_error: Arc::new(Mutex::new(None)),
            dropped_forwarded_output_bytes: Arc::new(AtomicU64::new(0)),
        }
    }

    pub async fn start(
        &self,
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<ProcessIdentity, LifecycleError> {
        let deadline = operation_deadline(timeout)?;
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(LifecycleError::Cancelled),
            operation = tokio::time::timeout_at(deadline, self.operation.lock()) => {
                operation.map_err(|_| LifecycleError::Timeout { phase: "operation lock" })?
            },
        };
        self.start_inner(deadline, cancellation).await
    }

    pub(super) async fn restart_after_failure(
        &self,
        startup_timeout: Duration,
        shutdown_timeout: Duration,
        cancellation: &CancellationToken,
        expected_stamp: (u64, u64),
    ) -> Result<ProcessIdentity, LifecycleError> {
        operation_deadline(startup_timeout)?;
        let deadline = operation_deadline(shutdown_timeout)?;
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(LifecycleError::Cancelled),
            operation = tokio::time::timeout_at(deadline, self.operation.lock()) => {
                operation.map_err(|_| LifecycleError::Timeout { phase: "operation lock" })?
            },
        };
        {
            let status = self.status();
            if (status.generation, status.stop_revision) != expected_stamp
                || status.state != ProcessState::Failed
            {
                return Err(LifecycleError::Cancelled);
            }
        }
        self.stop_inner(deadline).await?;
        self.start_inner(operation_deadline(startup_timeout)?, cancellation)
            .await
    }

    pub(super) async fn start_or_reuse(
        &self,
        startup_timeout: Duration,
        shutdown_timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<(ProcessIdentity, bool), LifecycleError> {
        operation_deadline(shutdown_timeout)?;
        let mut deadline = operation_deadline(startup_timeout)?;
        let _operation = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(LifecycleError::Cancelled),
            operation = tokio::time::timeout_at(deadline, self.operation.lock()) => {
                operation.map_err(|_| LifecycleError::Timeout { phase: "operation lock" })?
            },
        };
        if cancellation.is_cancelled() {
            return Err(LifecycleError::Cancelled);
        }
        let state = self.status().state;
        if state == ProcessState::Running {
            let identity = self
                .status()
                .identity
                .clone()
                .ok_or(LifecycleError::ProcessIdentityUnavailable)?;
            self.wait_for_readiness(&identity, deadline, cancellation)
                .await?;
            return Ok((identity, true));
        }
        if state == ProcessState::Failed {
            {
                let mut status = self.status();
                status.stop_revision = status.stop_revision.wrapping_add(1);
                status.notifications.notify_one();
            }
            self.stop_inner(operation_deadline(shutdown_timeout)?)
                .await?;
            deadline = operation_deadline(startup_timeout)?;
        }
        self.start_inner(deadline, cancellation)
            .await
            .map(|identity| (identity, false))
    }

    async fn start_inner(
        &self,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<ProcessIdentity, LifecycleError> {
        if cancellation.is_cancelled() {
            return Err(LifecycleError::Cancelled);
        }
        {
            let status = self.status();
            if status.state == ProcessState::Failed && status.runtime.is_some() {
                return Err(LifecycleError::ProcessStillManaged);
            }
            if !status.state.can_transition_to(ProcessState::Starting) {
                return Err(LifecycleError::InvalidTransition {
                    from: status.state,
                    to: ProcessState::Starting,
                });
            }
        }
        let (generation, previous_monitor) = {
            let mut status = self.status();
            status.transition(ProcessState::Starting)?;
            status.generation = status.generation.wrapping_add(1);
            status.identity = None;
            status.runtime = None;
            status.last_exit = None;
            status.last_error = None;
            (status.generation, status.monitor.take())
        };
        let mut transition = LifecycleTransition {
            status: &self.status,
            service_id: self.service.id(),
            operation: AdapterOperation::Start,
            completed: false,
        };
        if let Err(error) = abort_monitor(previous_monitor).await {
            self.fail_start(generation, &error).await?;
            return Err(error);
        }
        match self.finish_output_capture(deadline, cancellation).await {
            Ok(()) => {}
            Err(LifecycleError::Cancelled) => {
                self.finish_cancelled_start(generation).await?;
                return Err(LifecycleError::Cancelled);
            }
            Err(error) => {
                self.fail_start(generation, &error).await?;
                return Err(error);
            }
        }
        while self.output_receiver.lock().await.try_recv().is_ok() {}
        *self.output_error.lock().await = None;

        let prepared = match cancellable_deadline(
            deadline,
            cancellation,
            "prepare",
            self.adapter.prepare(&self.service),
        )
        .await
        {
            Ok(prepared) => prepared,
            Err(LifecycleError::Cancelled) => {
                self.finish_cancelled_start(generation).await?;
                return Err(LifecycleError::Cancelled);
            }
            Err(error) => {
                self.fail_start(generation, &error).await?;
                return Err(error);
            }
        };

        let runtime = match cancellable_deadline(
            deadline,
            cancellation,
            "start",
            self.adapter.start(prepared),
        )
        .await
        {
            Ok(runtime) => Arc::new(runtime),
            Err(LifecycleError::Cancelled) => {
                self.finish_cancelled_start(generation).await?;
                return Err(LifecycleError::Cancelled);
            }
            Err(error) => {
                self.fail_start(generation, &error).await?;
                return Err(error);
            }
        };

        self.status().runtime = Some(runtime.clone());
        let Some(identity) = runtime.runtime_info().process_identity else {
            let cleanup = tokio::time::timeout_at(deadline, async {
                self.adapter
                    .stop(&runtime, deadline.saturating_duration_since(Instant::now()))
                    .await?;
                runtime.wait_for_exit().await.map(|_| ())
            })
            .await;
            let cleanup_error = match cleanup {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(_) => Some(AdapterError::new(
                    self.service.id().clone(),
                    AdapterOperation::Stop,
                    AdapterErrorKind::Timeout,
                    "Timed out cleaning up service without process identity",
                    true,
                )),
            };
            let mut status = self.status();
            if status.generation == generation && status.state == ProcessState::Starting {
                status.transition(ProcessState::Failed)?;
                status.last_error = Some(cleanup_error.clone().unwrap_or_else(|| {
                    AdapterError::new(
                        self.service.id().clone(),
                        AdapterOperation::Start,
                        AdapterErrorKind::Other,
                        LifecycleError::ProcessIdentityUnavailable.to_string(),
                        false,
                    )
                }));
                status.publish(LifecycleEventKind::StartupFailed);
            }
            return Err(cleanup_error
                .map(LifecycleError::Adapter)
                .unwrap_or(LifecycleError::ProcessIdentityUnavailable));
        };

        {
            let mut status = self.status();
            status.transition(ProcessState::Running)?;
            status.identity = Some(identity.clone());
            status.changed();
        }

        let (output_sender, output_receiver) = mpsc::channel(LIFECYCLE_OUTPUT_CAPACITY);
        *self.output_receiver.lock().await = output_receiver;
        let output_runtime = runtime.clone();
        let output_service = self.service.clone();
        let output_sink = self.output_sink.clone();
        let project_id = self.project_id.clone();
        let output_error = self.output_error.clone();
        let dropped_forwarded_output_bytes = self.dropped_forwarded_output_bytes.clone();
        let output_shutdown = self.output_shutdown.clone();
        let mut capture = self.output_task.lock().await;
        let output_task = tokio::spawn(async move {
            let mut writer = match (&output_sink, &project_id) {
                (Some(sink), Some(id)) => sink.begin_capture(id, &output_service),
                _ => None,
            };
            let mut observed_loss = 0;
            loop {
                let output = tokio::select! {
                    biased;
                    _ = output_shutdown.cancelled() => break,
                    output = output_runtime.next_output() => output,
                };
                let Some(output) = output else {
                    break;
                };
                let lost = output_runtime.dropped_output_bytes();
                let result = if let Some(writer) = writer.as_mut() {
                    if lost > observed_loss {
                        writer.output_lost(lost - observed_loss);
                        observed_loss = lost;
                    }
                    writer.persist(&output).await
                } else if let (Some(sink), Some(id)) = (&output_sink, &project_id) {
                    sink.persist(id, &output_service, &output).await
                } else {
                    Ok(())
                };
                if let Err(error) = result {
                    *output_error.lock().await = Some(error);
                }
                if let Err(error) = output_sender.try_send(output) {
                    let dropped_output = match error {
                        mpsc::error::TrySendError::Full(output)
                        | mpsc::error::TrySendError::Closed(output) => output,
                    };
                    dropped_forwarded_output_bytes
                        .fetch_add(dropped_output.bytes.len() as u64, Ordering::Relaxed);
                }
            }
            if let Some(writer) = writer.as_mut() {
                let lost = output_runtime.dropped_output_bytes();
                if lost > observed_loss {
                    writer.output_lost(lost - observed_loss);
                }
                if let Err(error) = writer.finish().await {
                    *output_error.lock().await = Some(error);
                }
            }
        });
        *capture = Some(output_task);
        drop(capture);

        let monitor = self.monitor_exit(generation, identity.clone(), runtime);
        {
            let mut status = self.status();
            if status.generation == generation
                && status.identity.as_ref() == Some(&identity)
                && status.state == ProcessState::Running
            {
                status.monitor = Some(monitor);
            } else {
                monitor.abort();
            }
        }

        transition.completed = true;
        self.wait_for_readiness(&identity, deadline, cancellation)
            .await?;
        Ok(identity)
    }

    pub async fn stop(&self, timeout: Duration) -> Result<(), LifecycleError> {
        let deadline = operation_deadline(timeout)?;
        let _operation = tokio::time::timeout_at(deadline, self.operation.lock())
            .await
            .map_err(|_| LifecycleError::Timeout {
                phase: "operation lock",
            })?;
        {
            let mut status = self.status();
            status.stop_revision = status.stop_revision.wrapping_add(1);
            status.notifications.notify_one();
        }
        self.stop_inner(deadline).await
    }

    async fn stop_inner(&self, deadline: Instant) -> Result<(), LifecycleError> {
        let (runtime, monitor) = {
            let mut status = self.status();
            match status.state {
                ProcessState::Stopped => (None, status.monitor.take()),
                ProcessState::Starting | ProcessState::Stopping => {
                    return Err(LifecycleError::InvalidTransition {
                        from: status.state,
                        to: ProcessState::Stopping,
                    });
                }
                ProcessState::Running | ProcessState::Failed => {
                    if status.runtime.is_none() {
                        status.transition(ProcessState::Stopped)?;
                        (None, status.monitor.take())
                    } else {
                        status.transition(ProcessState::Stopping)?;
                        (status.runtime.clone(), status.monitor.take())
                    }
                }
            }
        };
        let mut transition = LifecycleTransition {
            status: &self.status,
            service_id: self.service.id(),
            operation: AdapterOperation::Stop,
            completed: false,
        };
        if let Err(error) = abort_monitor(monitor).await {
            if runtime.is_some() {
                let error = error
                    .adapter_error(self.service.id(), AdapterOperation::Stop)
                    .unwrap_or_else(|| {
                        AdapterError::new(
                            self.service.id().clone(),
                            AdapterOperation::Stop,
                            AdapterErrorKind::Other,
                            error.to_string(),
                            false,
                        )
                    });
                self.fail_stop(error.clone()).await?;
            }
            return Err(error);
        }

        let Some(runtime) = runtime else {
            self.status().notifications.notify_one();
            return Ok(());
        };
        let stop_result = tokio::time::timeout_at(
            deadline,
            self.adapter
                .stop(&runtime, deadline.saturating_duration_since(Instant::now())),
        )
        .await;
        match stop_result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                self.fail_stop(error.clone()).await?;
                return Err(LifecycleError::Adapter(error));
            }
            Err(_) => {
                let error = AdapterError::new(
                    self.service.id().clone(),
                    AdapterOperation::Stop,
                    AdapterErrorKind::Timeout,
                    "Timed out stopping service process",
                    true,
                );
                self.fail_stop(error).await?;
                return Err(LifecycleError::Timeout { phase: "stop" });
            }
        }

        let exit = match tokio::time::timeout_at(deadline, runtime.wait_for_exit()).await {
            Ok(Ok(exit)) => exit,
            Ok(Err(error)) => {
                self.fail_stop(error.clone()).await?;
                return Err(LifecycleError::Adapter(error));
            }
            Err(_) => {
                let error = AdapterError::new(
                    self.service.id().clone(),
                    AdapterOperation::Wait,
                    AdapterErrorKind::Timeout,
                    "Timed out waiting for stopped service process",
                    true,
                );
                self.fail_stop(error).await?;
                return Err(LifecycleError::Timeout { phase: "exit wait" });
            }
        };

        let mut status = self.status();
        status.transition(ProcessState::Stopped)?;
        status.last_exit = Some(exit);
        status.last_error = None;
        status.changed();
        transition.completed = true;
        Ok(())
    }

    pub(super) async fn dependency_failed(
        &self,
        dependency_id: &ServiceId,
        timeout: Duration,
    ) -> Result<(), LifecycleError> {
        let deadline = operation_deadline(timeout)?;
        let _operation = tokio::time::timeout_at(deadline, self.operation.lock())
            .await
            .map_err(|_| LifecycleError::Timeout {
                phase: "operation lock",
            })?;
        let result = self.stop_inner(deadline).await;
        let mut status = self.status();
        if status.state != ProcessState::Failed {
            status.transition(ProcessState::Failed)?;
        }
        if result.is_ok() {
            status.last_error = Some(AdapterError::new(
                self.service.id().clone(),
                AdapterOperation::Start,
                AdapterErrorKind::DependencyFailed,
                format!("Dependency {} is unavailable", dependency_id.as_str()),
                false,
            ));
        }
        status.changed();
        result
    }

    pub(super) async fn terminal_event(&self) -> Option<LifecycleEvent> {
        let status = self.status();
        status
            .event
            .as_ref()
            .filter(|event| event.generation == status.generation)
            .cloned()
    }

    pub(super) async fn restart_stamp(&self) -> (u64, u64) {
        let status = self.status();
        (status.generation, status.stop_revision)
    }

    pub async fn state(&self) -> ProcessState {
        self.status().state
    }

    pub(crate) fn snapshot(&self) -> LifecycleSnapshot {
        let status = self.status();
        LifecycleSnapshot {
            health: status.health.clone(),
            readiness: status.readiness(self.service.readiness_policy()),
            state: status.state,
            identity: status.identity.clone(),
            last_exit: status.last_exit.clone(),
            last_error: status.last_error.clone(),
            cleanup_required: status.runtime.is_some()
                && status.last_exit.is_none()
                && status.state != ProcessState::Stopped,
        }
    }

    pub async fn process_identity(&self) -> Option<ProcessIdentity> {
        self.status().identity.clone()
    }

    pub async fn runtime_info(&self) -> Option<RuntimeInfo> {
        self.status()
            .runtime
            .as_ref()
            .map(|runtime| runtime.runtime_info())
    }

    pub async fn next_output(&self) -> Option<ProcessOutput> {
        self.output_receiver.lock().await.recv().await
    }

    pub async fn last_output_error(&self) -> Option<String> {
        self.output_error.lock().await.clone()
    }

    pub(crate) async fn drain_output(&self, timeout: Duration) -> Result<(), LifecycleError> {
        self.finish_output_capture(operation_deadline(timeout)?, &CancellationToken::new())
            .await
    }

    pub async fn dropped_output_bytes(&self) -> u64 {
        let runtime_dropped = self
            .status()
            .runtime
            .as_ref()
            .map_or(0, |runtime| runtime.dropped_output_bytes());
        runtime_dropped.saturating_add(self.dropped_forwarded_output_bytes.load(Ordering::Relaxed))
    }

    pub async fn total_output_bytes(&self) -> u64 {
        self.status()
            .runtime
            .as_ref()
            .map_or(0, |runtime| runtime.total_output_bytes())
    }

    pub async fn last_exit(&self) -> Option<ProcessExit> {
        self.status().last_exit.clone()
    }

    pub async fn last_error(&self) -> Option<AdapterError> {
        self.status().last_error.clone()
    }

    fn status(&self) -> StdMutexGuard<'_, LifecycleStatus<A::Runtime>> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn monitor_exit(
        &self,
        generation: u64,
        identity: ProcessIdentity,
        runtime: Arc<A::Runtime>,
    ) -> JoinHandle<()> {
        let status = self.status.clone();
        let shutdown = self.monitor_shutdown.clone();
        let service_id = self.service.id().clone();
        let health_adapter = self.adapter.clone();
        let health_runtime = runtime.clone();
        let health_configuration = self.service.health_check().cloned();
        let health_status = status.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                result = runtime.wait_for_exit() => result,
                _ = health::monitor(health_adapter, health_runtime, health_configuration, health_status, generation) => return,
            };

            let mut status = status.lock().unwrap_or_else(PoisonError::into_inner);
            if status.generation != generation
                || status.identity.as_ref() != Some(&identity)
                || status.state != ProcessState::Running
            {
                return;
            }

            match result {
                Ok(exit) => {
                    status.last_exit = Some(exit.clone());
                    if exit.success {
                        record_monitor_transition(&mut status, ProcessState::Stopped, &service_id);
                    } else {
                        record_monitor_transition(&mut status, ProcessState::Failed, &service_id);
                        status.last_error = Some(AdapterError::new(
                            service_id.clone(),
                            AdapterOperation::Wait,
                            AdapterErrorKind::Other,
                            format!("Service process exited with code {:?}", exit.code),
                            false,
                        ));
                    }
                    status.publish(LifecycleEventKind::Exited {
                        success: exit.success,
                    });
                }
                Err(error) => {
                    record_monitor_transition(&mut status, ProcessState::Failed, &service_id);
                    status.last_error = Some(error);
                    status.publish(LifecycleEventKind::Exited { success: false });
                }
            }
        })
    }

    async fn finish_cancelled_start(&self, generation: u64) -> Result<(), LifecycleError> {
        let mut status = self.status();
        if status.generation == generation && status.state == ProcessState::Starting {
            status.transition(ProcessState::Stopping)?;
            status.transition(ProcessState::Stopped)?;
        }
        Ok(())
    }

    async fn fail_start(
        &self,
        generation: u64,
        error: &LifecycleError,
    ) -> Result<(), LifecycleError> {
        let mut status = self.status();
        if status.generation == generation && status.state == ProcessState::Starting {
            status.transition(ProcessState::Failed)?;
            let operation = match error {
                LifecycleError::Timeout { phase: "prepare" } => AdapterOperation::Prepare,
                _ => AdapterOperation::Start,
            };
            status.last_error = error.adapter_error(self.service.id(), operation);
            status.publish(LifecycleEventKind::StartupFailed);
        }
        Ok(())
    }

    async fn fail_stop(&self, error: AdapterError) -> Result<(), LifecycleError> {
        let mut status = self.status();
        if status.state == ProcessState::Stopping {
            status.transition(ProcessState::Failed)?;
            status.last_error = Some(error);
            status.changed();
        }
        Ok(())
    }

    async fn finish_output_capture(
        &self,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<(), LifecycleError> {
        let mut output_task = self.output_task.lock().await;
        if let Some(task) = output_task.as_mut() {
            let result = tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err(LifecycleError::Cancelled),
                result = tokio::time::timeout_at(deadline, task) => match result {
                    Ok(result) => result,
                    Err(_) => return Err(LifecycleError::Timeout { phase: "output capture" }),
                },
            };
            *output_task = None;
            result.map_err(|error| LifecycleError::OutputCaptureFailed {
                message: error.to_string(),
            })?;
        }
        Ok(())
    }
}

impl<A: ServiceAdapter> Drop for ServiceLifecycle<A> {
    fn drop(&mut self) {
        self.monitor_shutdown.cancel();
        self.output_shutdown.cancel();
        if let Some(output_task) = self.output_task.get_mut().take() {
            output_task.abort();
        }
    }
}

impl LifecycleError {
    fn adapter_error(
        &self,
        service_id: &ServiceId,
        operation: AdapterOperation,
    ) -> Option<AdapterError> {
        match self {
            Self::Adapter(error) => Some(error.clone()),
            Self::Timeout { phase } => Some(AdapterError::new(
                service_id.clone(),
                operation,
                AdapterErrorKind::Timeout,
                format!("Service operation timed out during {phase}"),
                true,
            )),
            Self::ProcessIdentityUnavailable
            | Self::MonitorFailed
            | Self::OutputCaptureFailed { .. } => Some(AdapterError::new(
                service_id.clone(),
                operation,
                AdapterErrorKind::Other,
                self.to_string(),
                false,
            )),
            _ => None,
        }
    }
}

fn operation_deadline(timeout: Duration) -> Result<Instant, LifecycleError> {
    if timeout.is_zero() {
        return Err(LifecycleError::InvalidTimeout);
    }
    Instant::now()
        .checked_add(timeout)
        .ok_or(LifecycleError::InvalidTimeout)
}

async fn cancellable_deadline<T, F>(
    deadline: Instant,
    cancellation: &CancellationToken,
    phase: &'static str,
    future: F,
) -> Result<T, LifecycleError>
where
    F: Future<Output = Result<T, AdapterError>> + Send,
{
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => Err(LifecycleError::Cancelled),
        result = tokio::time::timeout_at(deadline, future) => match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(LifecycleError::Adapter(error)),
            Err(_) => Err(LifecycleError::Timeout { phase }),
        },
    }
}

async fn abort_monitor(monitor: Option<JoinHandle<()>>) -> Result<(), LifecycleError> {
    if let Some(monitor) = monitor {
        monitor.abort();
        if monitor.await.is_err_and(|error| !error.is_cancelled()) {
            return Err(LifecycleError::MonitorFailed);
        }
    }
    Ok(())
}

fn record_monitor_transition<R>(
    status: &mut LifecycleStatus<R>,
    next: ProcessState,
    service_id: &ServiceId,
) {
    if let Err(error) = status.transition(next) {
        status.last_error = Some(AdapterError::new(
            service_id.clone(),
            AdapterOperation::Wait,
            AdapterErrorKind::Other,
            error.to_string(),
            false,
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, future::pending};

    use super::*;
    use crate::{
        domain::{
            AdapterKind, CommandSpec, EnvironmentValue, HealthStatus, ProcessIdentity, ProjectId,
            RuntimeInfo, ServiceId,
        },
        infrastructure::{NativeProcessAdapter, ProcessLogStore, ProcessLogStoreConfig},
    };

    mod concurrency;

    fn helper_service(environment: BTreeMap<String, EnvironmentValue>) -> Service {
        Service::new(
            ServiceId::new("lifecycle-test").expect("service ID should be valid"),
            "Lifecycle test",
            AdapterKind::NativeProcess,
            CommandSpec::new(
                std::env::current_exe().expect("test executable should be available"),
                vec![
                    "--exact".to_owned(),
                    "infrastructure::native_process::tests::child_process_helper".to_owned(),
                    "--ignored".to_owned(),
                    "--nocapture".to_owned(),
                ],
            )
            .expect("command should be valid"),
            None,
            environment,
            true,
            Vec::new(),
        )
        .expect("service should be valid")
    }

    fn marker(name: &str) -> (String, EnvironmentValue) {
        (name.to_owned(), EnvironmentValue::Literal("1".to_owned()))
    }

    async fn wait_for_state<A: ServiceAdapter + 'static>(
        lifecycle: &ServiceLifecycle<A>,
        expected: ProcessState,
    ) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if lifecycle.state().await == expected {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("lifecycle should reach expected state");
    }

    #[tokio::test]
    async fn tracks_identity_and_normal_process_exit() {
        let lifecycle = ServiceLifecycle::new(
            helper_service(BTreeMap::from([
                marker("DEVDECK_PROCESS_TEST_CHILD"),
                (
                    "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
                    EnvironmentValue::Literal("small".to_owned()),
                ),
            ])),
            NativeProcessAdapter,
        );
        let identity = lifecycle
            .start(Duration::from_secs(5), &CancellationToken::new())
            .await
            .expect("service should start");

        wait_for_state(&lifecycle, ProcessState::Stopped).await;
        assert_eq!(lifecycle.process_identity().await, Some(identity.clone()));
        assert!(identity.process_id.is_some());
        assert_eq!(
            lifecycle.last_exit().await,
            Some(ProcessExit {
                code: Some(0),
                success: true,
            })
        );
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        while let Some(output) = lifecycle.next_output().await {
            match output.stream {
                crate::domain::OutputStream::Stdout => stdout.extend(output.bytes),
                crate::domain::OutputStream::Stderr => stderr.extend(output.bytes),
            }
        }
        assert!(
            stdout
                .windows(b"stdout marker\n".len())
                .any(|bytes| bytes == b"stdout marker\n")
        );
        assert!(
            stderr
                .windows(b"stderr marker\n".len())
                .any(|bytes| bytes == b"stderr marker\n")
        );
        assert_eq!(
            lifecycle.total_output_bytes().await,
            (stdout.len() + stderr.len()) as u64
        );
    }

    #[tokio::test]
    async fn automatically_persists_process_output_from_lifecycle() {
        let directory =
            std::env::temp_dir().join(format!("devdeck-lifecycle-logs-{}", std::process::id()));
        let store = Arc::new(ProcessLogStore::new(ProcessLogStoreConfig::new(&directory)));
        let lifecycle = ServiceLifecycle::with_output_sink(
            ProjectId::new("project-alpha").expect("project ID should be valid"),
            helper_service(BTreeMap::from([
                marker("DEVDECK_PROCESS_TEST_CHILD"),
                (
                    "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
                    EnvironmentValue::Literal("small".to_owned()),
                ),
            ])),
            NativeProcessAdapter,
            store,
        );
        lifecycle
            .start(Duration::from_secs(5), &CancellationToken::new())
            .await
            .expect("service should start");

        wait_for_state(&lifecycle, ProcessState::Stopped).await;
        while lifecycle.next_output().await.is_some() {}

        assert_eq!(lifecycle.last_output_error().await, None);
        let mut entries = tokio::fs::read_dir(&directory)
            .await
            .expect("log directory should be readable");
        let entry = entries
            .next_entry()
            .await
            .expect("directory read should succeed")
            .expect("log file should exist");
        let content = tokio::fs::read_to_string(entry.path())
            .await
            .expect("log file should be readable");
        assert!(content.contains("stdout marker\\n"));
        assert!(content.contains("stderr marker\\n"));
        assert!(content.contains("project-alpha"));
        tokio::fs::remove_dir_all(directory)
            .await
            .expect("test log directory should be removed");
    }

    #[tokio::test]
    async fn records_failed_exit_and_allows_stopping_failed_service() {
        let lifecycle = ServiceLifecycle::new(
            helper_service(BTreeMap::from([
                marker("DEVDECK_PROCESS_TEST_CHILD"),
                marker("DEVDECK_PROCESS_TEST_FAIL"),
            ])),
            NativeProcessAdapter,
        );
        lifecycle
            .start(Duration::from_secs(5), &CancellationToken::new())
            .await
            .expect("service should start");

        wait_for_state(&lifecycle, ProcessState::Failed).await;
        assert_eq!(
            lifecycle.last_exit().await,
            Some(ProcessExit {
                code: Some(17),
                success: false,
            })
        );
        assert!(lifecycle.last_error().await.is_some());
        lifecycle
            .stop(Duration::from_secs(5))
            .await
            .expect("failed service with exited process should stop");
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    }

    #[tokio::test]
    async fn retries_stop_after_timeout_and_preserves_runtime_output() {
        let (exit_sender, exit_receiver) = watch::channel(None);
        let lifecycle = ServiceLifecycle::new(
            helper_service(BTreeMap::new()),
            RetryStopAdapter {
                exit_sender,
                stop_attempts: Arc::default(),
            },
        );
        lifecycle
            .start(Duration::from_secs(5), &CancellationToken::new())
            .await
            .expect("service should start");

        assert_eq!(
            lifecycle.stop(Duration::from_millis(1)).await,
            Err(LifecycleError::Timeout { phase: "stop" })
        );
        assert_eq!(lifecycle.state().await, ProcessState::Failed);
        assert!(lifecycle.runtime_info().await.is_some());

        lifecycle
            .stop(Duration::from_secs(1))
            .await
            .expect("retry should stop service");
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
        assert!(lifecycle.runtime_info().await.is_some());
        drop(exit_receiver);
    }

    #[tokio::test]
    async fn stops_running_process_with_explicit_timeout() {
        let lifecycle = ServiceLifecycle::new(
            helper_service(BTreeMap::from([
                marker("DEVDECK_PROCESS_TEST_CHILD"),
                marker("DEVDECK_PROCESS_TEST_HOLD"),
            ])),
            NativeProcessAdapter,
        );
        lifecycle
            .start(Duration::from_secs(5), &CancellationToken::new())
            .await
            .expect("service should start");

        lifecycle
            .stop(Duration::from_secs(5))
            .await
            .expect("service should stop");
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
        assert_eq!(
            lifecycle.last_exit().await.map(|exit| exit.success),
            Some(false)
        );
    }

    #[tokio::test]
    async fn output_capture_timeout_keeps_task_owned_until_lifecycle_drop() {
        let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
        let task = tokio::spawn(std::future::pending::<()>());
        let task_state = task.abort_handle();
        *lifecycle.output_task.lock().await = Some(task);
        assert_eq!(
            lifecycle
                .start(Duration::from_millis(10), &CancellationToken::new())
                .await,
            Err(LifecycleError::Timeout {
                phase: "output capture"
            })
        );
        assert_eq!(lifecycle.state().await, ProcessState::Failed);
        assert!(lifecycle.output_task.lock().await.is_some());
        assert!(!task_state.is_finished());
        drop(lifecycle);
        tokio::time::timeout(Duration::from_secs(1), async {
            while !task_state.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("capture task must terminate with lifecycle");
    }

    #[tokio::test]
    async fn queued_manual_stop_cancels_automatic_start_before_adapter_runs() {
        let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
        let cancellation = CancellationToken::new();
        let operation = lifecycle.operation.lock().await;
        let mut stop = Box::pin(lifecycle.stop(Duration::from_secs(1)));
        std::future::poll_fn(|context| {
            assert!(stop.as_mut().poll(context).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        let mut restart = Box::pin(lifecycle.restart_after_failure(
            Duration::from_secs(1),
            Duration::from_secs(1),
            &cancellation,
            (0, 0),
        ));
        std::future::poll_fn(|context| {
            assert!(restart.as_mut().poll(context).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        drop(operation);
        let (stopped, restarted) = tokio::join!(stop, restart);
        assert_eq!(stopped, Ok(()));
        assert_eq!(restarted, Err(LifecycleError::Cancelled));
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    }

    #[tokio::test]
    async fn cancelled_start_returns_to_stopped_state() {
        let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);
        let cancellation = CancellationToken::new();
        cancellation.cancel();

        assert_eq!(
            lifecycle.start(Duration::from_secs(1), &cancellation).await,
            Err(LifecycleError::Cancelled)
        );
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    }

    #[tokio::test]
    async fn start_timeout_moves_service_to_failed_state() {
        let lifecycle = ServiceLifecycle::new(helper_service(BTreeMap::new()), PendingAdapter);

        assert_eq!(
            lifecycle
                .start(Duration::from_millis(10), &CancellationToken::new())
                .await,
            Err(LifecycleError::Timeout { phase: "start" })
        );
        assert_eq!(lifecycle.state().await, ProcessState::Failed);
        assert_eq!(
            lifecycle.last_error().await.map(|error| error.kind),
            Some(AdapterErrorKind::Timeout)
        );
    }

    #[tokio::test]
    async fn cancellation_interrupts_pending_start() {
        let lifecycle = Arc::new(ServiceLifecycle::new(
            helper_service(BTreeMap::new()),
            PendingAdapter,
        ));
        let cancellation = CancellationToken::new();
        let task_lifecycle = lifecycle.clone();
        let task_cancellation = cancellation.clone();
        let task = tokio::spawn(async move {
            task_lifecycle
                .start(Duration::from_secs(5), &task_cancellation)
                .await
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancellation.cancel();

        assert_eq!(task.await.unwrap(), Err(LifecycleError::Cancelled));
        assert_eq!(lifecycle.state().await, ProcessState::Stopped);
    }

    struct PendingAdapter;

    struct RetryStopAdapter {
        exit_sender: watch::Sender<Option<ProcessExit>>,
        stop_attempts: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct RetryStopRuntime {
        exit_receiver: watch::Receiver<Option<ProcessExit>>,
        service_id: ServiceId,
    }

    impl AdapterRuntime for RetryStopRuntime {
        fn runtime_info(&self) -> RuntimeInfo {
            RuntimeInfo {
                process_id: Some(2),
                process_identity: Some(ProcessIdentity {
                    instance_id: 2,
                    process_id: Some(2),
                }),
                endpoints: Vec::new(),
                exit_code: None,
            }
        }

        async fn wait_for_exit(&self) -> Result<ProcessExit, AdapterError> {
            let mut receiver = self.exit_receiver.clone();
            loop {
                if let Some(exit) = receiver.borrow().clone() {
                    return Ok(exit);
                }
                receiver.changed().await.map_err(|_| {
                    AdapterError::new(
                        self.service_id.clone(),
                        AdapterOperation::Wait,
                        AdapterErrorKind::Other,
                        "Exit signal closed",
                        false,
                    )
                })?;
            }
        }
    }

    impl ServiceAdapter for RetryStopAdapter {
        type Prepared = ServiceId;
        type Runtime = RetryStopRuntime;

        fn kind(&self) -> AdapterKind {
            AdapterKind::NativeProcess
        }

        async fn validate(&self, _service: &Service) -> Result<(), AdapterError> {
            Ok(())
        }

        async fn prepare(&self, service: &Service) -> Result<Self::Prepared, AdapterError> {
            Ok(service.id().clone())
        }

        async fn start(&self, service_id: ServiceId) -> Result<Self::Runtime, AdapterError> {
            Ok(RetryStopRuntime {
                exit_receiver: self.exit_sender.subscribe(),
                service_id,
            })
        }

        async fn health_check(
            &self,
            _runtime: &Self::Runtime,
        ) -> Result<Option<HealthStatus>, AdapterError> {
            Ok(None)
        }

        async fn stop(
            &self,
            _runtime: &Self::Runtime,
            _timeout: Duration,
        ) -> Result<(), AdapterError> {
            if self
                .stop_attempts
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                == 0
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
                return Err(AdapterError::new(
                    ServiceId::new("lifecycle-test").expect("service ID should be valid"),
                    AdapterOperation::Stop,
                    AdapterErrorKind::Io,
                    "First stop attempt failed",
                    true,
                ));
            }
            self.exit_sender.send_replace(Some(ProcessExit {
                code: Some(0),
                success: true,
            }));
            Ok(())
        }
    }

    struct PendingRuntime;

    impl AdapterRuntime for PendingRuntime {
        fn runtime_info(&self) -> RuntimeInfo {
            RuntimeInfo {
                process_id: Some(1),
                process_identity: Some(ProcessIdentity {
                    instance_id: 1,
                    process_id: Some(1),
                }),
                endpoints: Vec::new(),
                exit_code: None,
            }
        }

        async fn wait_for_exit(&self) -> Result<ProcessExit, AdapterError> {
            pending().await
        }
    }

    impl ServiceAdapter for PendingAdapter {
        type Prepared = ();
        type Runtime = PendingRuntime;

        fn kind(&self) -> AdapterKind {
            AdapterKind::NativeProcess
        }

        async fn validate(&self, _service: &Service) -> Result<(), AdapterError> {
            Ok(())
        }

        async fn prepare(&self, _service: &Service) -> Result<(), AdapterError> {
            Ok(())
        }

        async fn start(&self, _prepared: ()) -> Result<Self::Runtime, AdapterError> {
            pending().await
        }

        async fn health_check(
            &self,
            _runtime: &Self::Runtime,
        ) -> Result<Option<HealthStatus>, AdapterError> {
            Ok(None)
        }

        async fn stop(
            &self,
            _runtime: &Self::Runtime,
            _timeout: Duration,
        ) -> Result<(), AdapterError> {
            Ok(())
        }
    }
}
