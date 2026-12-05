use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Serialize;
use tauri::{Emitter, Manager, Runtime};
use tokio::sync::watch;

use super::error::IpcError;
use crate::{
    application::{ProjectRuntimeStatus, RuntimeAction, RuntimeController},
    domain::{ProjectId, ServiceId},
    infrastructure::{NativeProcessAdapter, ProcessLogStore, SqliteProjectRepository},
};

pub(crate) type DesktopRuntime = RuntimeController<NativeProcessAdapter>;
pub(crate) const RUNTIME_CHANGED_EVENT: &str = "devdeck://runtime-changed";
pub(crate) const LOGS_CHANGED_EVENT: &str = "devdeck://logs-changed";

#[derive(Clone, Serialize)]
struct RuntimeChanged {
    version: u8,
    revision: String,
}

pub(crate) struct RuntimeTasks {
    shutdown: watch::Sender<bool>,
    observer: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    exit_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub exit_ready: AtomicBool,
}

impl RuntimeTasks {
    pub fn start<R: Runtime>(
        app: tauri::AppHandle<R>,
        controller: &DesktopRuntime,
        logs: &ProcessLogStore,
    ) -> Arc<Self> {
        let (shutdown, mut cancelled) = watch::channel(false);
        let mut changes = controller.subscribe();
        let mut log_changes = logs.subscribe();
        let observer = tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(500));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = cancelled.changed() => return,
                    result = changes.changed() => { if result.is_err() { return; } },
                    _ = interval.tick() => {
                        if !log_changes.borrow().has_changed() { continue; }
                        let revision = log_changes.borrow_and_update().to_string();
                        if let Err(error) = app.emit(LOGS_CHANGED_EVENT, RuntimeChanged { version: 1, revision }) {
                            eprintln!("Could not publish log update notification: {error}");
                        }
                        continue;
                    },
                }
                let revision = changes.borrow_and_update().to_string();
                if let Err(error) = app.emit(
                    RUNTIME_CHANGED_EVENT,
                    RuntimeChanged {
                        version: 1,
                        revision,
                    },
                ) {
                    eprintln!("Could not publish runtime state notification: {error}");
                }
            }
        });
        Arc::new(Self {
            shutdown,
            observer: Mutex::new(Some(observer)),
            exit_task: Mutex::new(None),
            exit_ready: AtomicBool::new(false),
        })
    }

    pub fn request_exit<R: Runtime>(self: &Arc<Self>, app: tauri::AppHandle<R>, code: i32) {
        let mut task = self
            .exit_task
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if task
            .as_ref()
            .is_some_and(|task| !task.inner().is_finished())
        {
            return;
        }
        let state = self.clone();
        *task = Some(tauri::async_runtime::spawn(async move {
            let controller = app.state::<Arc<DesktopRuntime>>().inner().clone();
            if !controller.shutdown().await {
                return;
            }
            state.stop_observer().await;
            state.exit_ready.store(true, Ordering::SeqCst);
            app.exit(code);
        }));
    }

    pub(super) async fn stop_observer(&self) {
        self.shutdown.send_replace(true);
        let observer = self
            .observer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(observer) = observer
            && observer.await.is_err()
        {
            eprintln!("Runtime state observer could not finish cleanly.");
        }
    }
}

impl Drop for RuntimeTasks {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
        if let Some(task) = self
            .observer
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            task.abort();
        }
        if let Some(task) = self
            .exit_task
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            task.abort();
        }
    }
}

#[tauri::command]
pub async fn get_project_runtime(
    repository: tauri::State<'_, SqliteProjectRepository>,
    runtime: tauri::State<'_, Arc<DesktopRuntime>>,
    project_id: String,
) -> Result<ProjectRuntimeStatus, IpcError> {
    let id = ProjectId::new(project_id).map_err(crate::application::ApplicationError::from)?;
    runtime.status(&*repository, id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn control_project(
    repository: tauri::State<'_, SqliteProjectRepository>,
    runtime: tauri::State<'_, Arc<DesktopRuntime>>,
    project_id: String,
    action: RuntimeAction,
    service_id: Option<String>,
) -> Result<ProjectRuntimeStatus, IpcError> {
    let id = ProjectId::new(project_id).map_err(crate::application::ApplicationError::from)?;
    let service_id = service_id
        .map(ServiceId::new)
        .transpose()
        .map_err(crate::application::ApplicationError::from)?;
    runtime
        .control(&*repository, id, action, service_id)
        .await
        .map_err(Into::into)
}

pub(crate) fn desktop_options()
-> Result<crate::application::StartOptions, crate::application::OrchestrationError> {
    crate::application::StartOptions::new(
        4,
        Duration::from_secs(30),
        crate::application::DependencyReadiness::ProcessRunning,
    )?
    .with_shutdown_timeout(Duration::from_secs(10))
}
