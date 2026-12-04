use std::path::Path;

use anyhow::{Context, ensure};
use sqlx::{
    Row, SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use crate::{
    application::ProjectRepository,
    domain::{Project, ProjectConfiguration, ProjectId},
};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct SqliteProjectRepository {
    pool: SqlitePool,
}

impl SqliteProjectRepository {
    pub async fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .context("open DevDeck SQLite database")?;

        MIGRATOR
            .run(&pool)
            .await
            .context("apply DevDeck SQLite migrations")?;

        Ok(Self { pool })
    }

    #[cfg(test)]
    pub(crate) async fn from_pool(pool: SqlitePool) -> anyhow::Result<Self> {
        MIGRATOR
            .run(&pool)
            .await
            .context("apply DevDeck SQLite migrations")?;

        Ok(Self { pool })
    }

    fn decode_project(id: &str, configuration: &str) -> anyhow::Result<Project> {
        let project = serde_json::from_str::<ProjectConfiguration>(configuration)
            .context("deserialize stored project configuration")?
            .into_project();
        ensure!(
            project.id().as_str() == id,
            "stored project ID does not match its database key"
        );
        Ok(project)
    }
}

impl ProjectRepository for SqliteProjectRepository {
    async fn create(&self, project: &Project) -> anyhow::Result<bool> {
        project
            .validate()
            .context("validate project before saving")?;
        let configuration = serde_json::to_string(&ProjectConfiguration::new(project.clone()))
            .context("serialize project configuration")?;

        sqlx::query(
            "INSERT INTO projects (id, configuration_json) VALUES (?, ?) \
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(project.id().as_str())
        .bind(configuration)
        .execute(&self.pool)
        .await
        .context("create project configuration")
        .map(|result| result.rows_affected() > 0)
    }

    async fn update(&self, project: &Project) -> anyhow::Result<bool> {
        project
            .validate()
            .context("validate project before updating")?;
        let configuration = serde_json::to_string(&ProjectConfiguration::new(project.clone()))
            .context("serialize project configuration")?;

        sqlx::query("UPDATE projects SET configuration_json = ? WHERE id = ?")
            .bind(configuration)
            .bind(project.id().as_str())
            .execute(&self.pool)
            .await
            .context("update project configuration")
            .map(|result| result.rows_affected() > 0)
    }

    async fn find(&self, id: &ProjectId) -> anyhow::Result<Option<Project>> {
        let configuration =
            sqlx::query_scalar::<_, String>("SELECT configuration_json FROM projects WHERE id = ?")
                .bind(id.as_str())
                .fetch_optional(&self.pool)
                .await
                .context("load project configuration")?;

        configuration
            .map(|configuration| Self::decode_project(id.as_str(), &configuration))
            .transpose()
    }

    async fn list(&self) -> anyhow::Result<Vec<Project>> {
        let rows = sqlx::query("SELECT id, configuration_json FROM projects ORDER BY id")
            .fetch_all(&self.pool)
            .await
            .context("list project configurations")?;

        rows.into_iter()
            .map(|row| {
                let id: String = row.try_get("id").context("read project ID")?;
                let configuration: String = row
                    .try_get("configuration_json")
                    .context("read project configuration")?;
                Self::decode_project(&id, &configuration)
            })
            .collect()
    }

    async fn delete(&self, id: &ProjectId) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM projects WHERE id = ?")
            .bind(id.as_str())
            .execute(&self.pool)
            .await
            .context("delete project configuration")?;

        Ok(result.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::*;
    use crate::domain::{AdapterKind, CommandSpec, EnvironmentValue, Service, ServiceId};

    static NEXT_DATABASE_ID: AtomicU64 = AtomicU64::new(0);

    async fn repository() -> SqliteProjectRepository {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("in-memory database should open");
        SqliteProjectRepository::from_pool(pool)
            .await
            .expect("migration should apply")
    }

    fn project(name: &str) -> Project {
        let service = Service::new(
            ServiceId::new("api").expect("service ID should be valid"),
            "API",
            AdapterKind::NativeProcess,
            CommandSpec::new("node", vec!["server.js".to_owned()])
                .expect("command should be valid"),
            None,
            BTreeMap::from([(
                "TOKEN".to_owned(),
                EnvironmentValue::SecretRef(
                    crate::domain::SecretReference::new("api-token")
                        .expect("secret reference should be valid"),
                ),
            )]),
            true,
            vec![],
        )
        .expect("service should be valid");

        Project::new(
            ProjectId::new("project-1").expect("project ID should be valid"),
            name,
            "C:/projects/example",
            vec![service],
        )
        .expect("project should be valid")
    }

    #[tokio::test]
    async fn migration_and_repository_operations_preserve_validated_projects() {
        let repository = repository().await;
        MIGRATOR
            .run(&repository.pool)
            .await
            .expect("migration should be safe to rerun");

        let initial_project = project("Example");
        assert!(
            repository
                .create(&initial_project)
                .await
                .expect("project should create")
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT json_extract(configuration_json, '$.schema_version') FROM projects"
            )
            .fetch_one(&repository.pool)
            .await
            .expect("stored configuration version should be readable"),
            1
        );

        assert_eq!(
            repository
                .find(initial_project.id())
                .await
                .expect("project lookup should succeed"),
            Some(initial_project.clone())
        );
        assert_eq!(
            repository
                .list()
                .await
                .expect("project list should succeed"),
            vec![initial_project]
        );

        let updated = project("Updated");
        assert!(
            repository
                .update(&updated)
                .await
                .expect("saving an existing project should update it")
        );
        assert_eq!(
            repository.find(updated.id()).await.unwrap(),
            Some(updated.clone())
        );

        assert!(
            repository
                .delete(updated.id())
                .await
                .expect("project delete should succeed")
        );
        assert!(
            !repository
                .delete(updated.id())
                .await
                .expect("repeated delete should succeed")
        );
        assert_eq!(repository.find(updated.id()).await.unwrap(), None);
    }

    #[tokio::test]
    async fn project_use_cases_create_update_select_and_remove_metadata_only() {
        use crate::application::{
            ApplicationError, create_project, list_projects, remove_project, select_project,
            update_project,
        };

        let repository = repository().await;
        let source_directory = std::env::temp_dir().join(format!(
            "devdeck-project-source-{}-{}",
            std::process::id(),
            NEXT_DATABASE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&source_directory).expect("source directory should be created");
        let source_file = source_directory.join("keep.txt");
        std::fs::write(&source_file, "keep").expect("source file should be created");

        let draft = |name: &str| {
            serde_json::from_value(serde_json::json!({
                "id": "managed-project",
                "name": name,
                "rootDirectory": source_directory,
                "services": []
            }))
            .expect("project draft should deserialize")
        };

        let created = create_project(&repository, draft("Created"))
            .await
            .expect("create should succeed");
        assert_eq!(created.name(), "Created");
        assert!(matches!(
            create_project(&repository, draft("Duplicate")).await,
            Err(ApplicationError::ProjectAlreadyExists(_))
        ));
        assert_eq!(list_projects(&repository).await.unwrap().len(), 1);

        let selected = select_project(&repository, "managed-project".to_owned())
            .await
            .expect("select should load configuration");
        assert_eq!(selected.project().name(), "Created");

        let updated = update_project(&repository, draft("Updated"))
            .await
            .expect("update should succeed");
        assert_eq!(updated.name(), "Updated");
        assert!(matches!(
            update_project(
                &repository,
                serde_json::from_value(serde_json::json!({
                    "id": "missing",
                    "name": "Missing",
                    "rootDirectory": source_directory,
                    "services": []
                }))
                .expect("missing project draft should deserialize")
            )
            .await,
            Err(ApplicationError::ProjectNotFound(_))
        ));

        remove_project(&repository, "managed-project".to_owned())
            .await
            .expect("remove should delete project metadata");
        assert!(
            select_project(&repository, "managed-project".to_owned())
                .await
                .is_err()
        );
        assert!(source_directory.is_dir());
        assert_eq!(
            std::fs::read_to_string(&source_file).expect("source file should remain"),
            "keep"
        );

        std::fs::remove_file(source_file).expect("source file should remain removable");
        std::fs::remove_dir(source_directory).expect("source directory should remain removable");
    }

    #[tokio::test]
    async fn persists_projects_across_database_reopen() {
        let path = std::env::temp_dir().join(format!(
            "devdeck-repository-{}-{}.sqlite3",
            std::process::id(),
            NEXT_DATABASE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let project = project("Persistent");

        let repository = SqliteProjectRepository::open(&path)
            .await
            .expect("file database should open");
        repository
            .create(&project)
            .await
            .expect("project should create on disk");
        repository.pool.close().await;
        drop(repository);

        let repository = SqliteProjectRepository::open(&path)
            .await
            .expect("existing database should reopen");
        assert_eq!(repository.find(project.id()).await.unwrap(), Some(project));
        repository.pool.close().await;
        drop(repository);
        std::fs::remove_file(path).expect("temporary database should be removed");
    }

    #[tokio::test]
    async fn rejects_invalid_stored_projects_and_mismatched_ids() {
        let repository = repository().await;
        let id = ProjectId::new("project-1").expect("project ID should be valid");
        sqlx::query("INSERT INTO projects (id, configuration_json) VALUES (?, ?)")
            .bind(id.as_str())
            .bind(r#"{"schema_version":1,"project":{"id":"other-id","name":"Example","root_directory":"root","services":[]}}"#)
            .execute(&repository.pool)
            .await
            .expect("test row should insert");

        assert!(repository.find(&id).await.is_err());
        sqlx::query("UPDATE projects SET configuration_json = ? WHERE id = ?")
            .bind(r#"{"schema_version":1,"project":{"id":"project-1","name":" ","root_directory":"root","services":[]}}"#)
            .bind(id.as_str())
            .execute(&repository.pool)
            .await
            .expect("test row should update");
        assert!(repository.find(&id).await.is_err());
        assert!(repository.list().await.is_err());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM projects")
                .fetch_one(&repository.pool)
                .await
                .expect("stored row should remain"),
            1
        );
    }

    #[tokio::test]
    async fn migration_wraps_legacy_project_configurations() {
        let repository = repository().await;
        let legacy =
            r#"{"id":"legacy-project","name":"Legacy","root_directory":"root","services":[]}"#;

        sqlx::query("INSERT INTO projects (id, configuration_json) VALUES (?, ?)")
            .bind("legacy-project")
            .bind(legacy)
            .execute(&repository.pool)
            .await
            .expect("legacy project should insert");
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 2")
            .execute(&repository.pool)
            .await
            .expect("migration record should be removable in test database");

        MIGRATOR
            .run(&repository.pool)
            .await
            .expect("legacy configuration migration should apply");

        let project = repository
            .find(&ProjectId::new("legacy-project").expect("project ID should be valid"))
            .await
            .expect("legacy project should load")
            .expect("legacy project should exist");
        assert_eq!(project.name(), "Legacy");
    }
}
