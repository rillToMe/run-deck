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
    use tauri::Manager;
    let app = tauri::Builder::default()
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
            let logs = std::sync::Arc::new(infrastructure::ProcessLogStore::new(
                infrastructure::ProcessLogStoreConfig::new(data_dir.join("logs")),
            ));
            app.manage(logs.clone());
            let controller = std::sync::Arc::new(application::RuntimeController::new(
                |_| infrastructure::NativeProcessAdapter,
                logs.clone(),
                ipc::runtime::desktop_options().map_err(std::io::Error::other)?,
                std::time::Duration::from_secs(10),
            ));
            app.manage(ipc::runtime::RuntimeTasks::start(
                app.handle().clone(),
                &controller,
                &logs,
            ));
            app.manage(controller);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            ipc::validate_project,
            ipc::create_project,
            ipc::update_project,
            ipc::list_projects,
            ipc::select_project,
            ipc::remove_project,
            ipc::runtime::get_project_runtime,
            ipc::runtime::control_project,
            ipc::logs::get_service_logs
        ])
        .build(tauri::generate_context!())?;
    app.run(|app, event| {
        let tasks = app.state::<std::sync::Arc<ipc::runtime::RuntimeTasks>>();
        if tasks.exit_ready.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        match event {
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } => {
                api.prevent_close();
                tasks.request_exit(app.clone(), 0);
            }
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                api.prevent_exit();
                tasks.request_exit(app.clone(), code.unwrap_or(0));
            }
            _ => {}
        }
    });
    Ok(())
}
