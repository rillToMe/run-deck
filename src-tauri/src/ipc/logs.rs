use std::sync::Arc;

use crate::{
    application::{ApplicationError, ServiceLogSnapshot},
    domain::{ProjectId, ServiceId},
    infrastructure::{ProcessLogStore, SqliteProjectRepository},
};

use super::error::IpcError;

#[tauri::command]
pub async fn get_service_logs(
    repository: tauri::State<'_, SqliteProjectRepository>,
    logs: tauri::State<'_, Arc<ProcessLogStore>>,
    project_id: String,
    service_id: String,
) -> Result<ServiceLogSnapshot, IpcError> {
    let project_id = ProjectId::new(project_id).map_err(ApplicationError::from)?;
    let service_id = ServiceId::new(service_id).map_err(ApplicationError::from)?;
    crate::application::get_service_logs(
        &*repository,
        logs.inner().as_ref(),
        project_id,
        service_id,
    )
    .await
    .map_err(Into::into)
}
