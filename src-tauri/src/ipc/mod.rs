mod error;

use crate::application::{
    ProjectDraft, ProjectSummary, create_project as create_project_use_case,
    list_projects as list_projects_use_case, remove_project as remove_project_use_case,
    select_project as select_project_use_case, update_project as update_project_use_case,
    validate_project as validate_project_use_case,
};
use crate::domain::ProjectConfiguration;

use self::error::IpcError;

#[tauri::command]
pub fn validate_project(project: ProjectDraft) -> Result<ProjectSummary, IpcError> {
    validate_project_use_case(project).map_err(Into::into)
}

#[tauri::command]
pub async fn create_project(
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    project: ProjectDraft,
) -> Result<ProjectSummary, IpcError> {
    create_project_use_case(&*repository, project)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_project(
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    project: ProjectDraft,
) -> Result<ProjectSummary, IpcError> {
    update_project_use_case(&*repository, project)
        .await
        .map_err(Into::into)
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
pub async fn remove_project(
    repository: tauri::State<'_, crate::infrastructure::SqliteProjectRepository>,
    id: String,
) -> Result<(), IpcError> {
    remove_project_use_case(&*repository, id)
        .await
        .map_err(Into::into)
}
