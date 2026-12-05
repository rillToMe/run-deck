mod error;
pub(crate) mod logs;
mod project_events;
pub(crate) mod runtime;

#[cfg(test)]
mod tests;

use crate::application::{
    ProjectDraft, ProjectSummary, create_project as create_project_use_case,
    list_projects as list_projects_use_case, select_project as select_project_use_case,
    validate_project as validate_project_use_case,
};
use crate::domain::ProjectConfiguration;

use self::error::IpcError;
use self::project_events::{ProjectChangeKind, notify_project_change};

#[tauri::command]
pub fn validate_project(project: ProjectDraft) -> Result<ProjectSummary, IpcError> {
    validate_project_use_case(project).map_err(Into::into)
}

#[tauri::command]
pub async fn create_project<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    project: ProjectDraft,
) -> Result<ProjectSummary, IpcError> {
    let summary = create_project_use_case(&*repository, project)
        .await
        .map_err(IpcError::from)?;
    notify_project_change(&app, summary.id(), ProjectChangeKind::Created);
    Ok(summary)
}

#[tauri::command]
pub async fn update_project<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    runtime: tauri::State<'_, std::sync::Arc<self::runtime::DesktopRuntime>>,
    project: ProjectDraft,
) -> Result<ProjectSummary, IpcError> {
    let summary = runtime
        .update_project(&*repository, project)
        .await
        .map_err(IpcError::from)?;
    notify_project_change(&app, summary.id(), ProjectChangeKind::Updated);
    Ok(summary)
}

#[tauri::command]
pub async fn list_projects(
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
) -> Result<Vec<ProjectSummary>, IpcError> {
    list_projects_use_case(&*repository)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn select_project(
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    id: String,
) -> Result<ProjectConfiguration, IpcError> {
    select_project_use_case(&*repository, id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn remove_project<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    runtime: tauri::State<'_, std::sync::Arc<self::runtime::DesktopRuntime>>,
    id: String,
) -> Result<(), IpcError> {
    runtime
        .remove_project(&*repository, id.clone())
        .await
        .map_err(IpcError::from)?;
    notify_project_change(&app, &id, ProjectChangeKind::Removed);
    Ok(())
}
