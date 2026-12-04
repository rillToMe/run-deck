use serde::Serialize;
use tauri::{Emitter, Runtime};

pub(super) const PROJECT_CHANGED_EVENT: &str = "devdeck://project-changed";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ProjectChangeKind {
    Created,
    Updated,
    Removed,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectChangeEvent<'a> {
    version: u8,
    project_id: &'a str,
    kind: ProjectChangeKind,
}

pub(super) fn notify_project_change<R: Runtime>(
    app: &tauri::AppHandle<R>,
    project_id: &str,
    kind: ProjectChangeKind,
) {
    if let Err(error) = app.emit(
        PROJECT_CHANGED_EVENT,
        ProjectChangeEvent {
            version: 1,
            project_id,
            kind,
        },
    ) {
        eprintln!("Could not publish project change notification: {error}");
    }
}
