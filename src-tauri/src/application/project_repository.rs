use std::future::Future;

use crate::domain::{Project, ProjectId};

pub trait ProjectRepository: Send + Sync {
    fn create(&self, project: &Project) -> impl Future<Output = anyhow::Result<bool>> + Send;

    fn update(&self, project: &Project) -> impl Future<Output = anyhow::Result<bool>> + Send;

    fn find(&self, id: &ProjectId) -> impl Future<Output = anyhow::Result<Option<Project>>> + Send;

    fn list(&self) -> impl Future<Output = anyhow::Result<Vec<Project>>> + Send;

    fn delete(&self, id: &ProjectId) -> impl Future<Output = anyhow::Result<bool>> + Send;
}
