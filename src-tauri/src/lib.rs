pub mod application;
pub mod domain;
pub mod infrastructure;
mod ipc;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            use tauri::Manager;

            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let repository = tauri::async_runtime::block_on(
                infrastructure::SqliteProjectRepository::open(data_dir.join("devdeck.sqlite3")),
            )
            .map_err(std::io::Error::other)?;
            app.manage(repository);
            app.manage(std::sync::Arc::new(infrastructure::ProcessLogStore::new(
                infrastructure::ProcessLogStoreConfig::new(data_dir.join("logs")),
            )));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            ipc::validate_project,
            ipc::create_project,
            ipc::update_project,
            ipc::list_projects,
            ipc::select_project,
            ipc::remove_project
        ])
        .run(tauri::generate_context!())
}
