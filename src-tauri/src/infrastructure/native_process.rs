use std::{
    collections::HashSet,
    env, fs, io,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
};

use super::process_tree::{ManagedProcessTree, configure_command};
use crate::domain::{
    AdapterError, AdapterErrorKind, AdapterKind, AdapterOperation, AdapterRuntime, HealthStatus,
    OutputStream, ProcessExit, ProcessIdentity, ProcessOutput, RuntimeInfo, Service,
    ServiceAdapter, ServiceId,
};

static NEXT_PROCESS_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);
const OUTPUT_CHANNEL_CAPACITY: usize = 128;
const OUTPUT_READ_BUFFER_SIZE: usize = 4096;

pub struct NativeProcessAdapter;

pub struct NativeProcessRuntime {
    alive: AtomicBool,
    health: Option<super::health::HealthProbeRunner>,
    // Drop process-tree guard before Child so its PID still anchors the POSIX group.
    process_tree: ManagedProcessTree,
    child: tokio::sync::Mutex<Child>,
    ports: Mutex<Option<super::ports::PortReservation>>,
    info: Mutex<RuntimeInfo>,
    output: tokio::sync::Mutex<mpsc::Receiver<ProcessOutput>>,
    output_readers: tokio::sync::Mutex<Vec<JoinHandle<Result<(), AdapterError>>>>,
    dropped_output_bytes: Arc<AtomicU64>,
    total_output_bytes: Arc<AtomicU64>,
    service_id: ServiceId,
}

pub struct PreparedProcess {
    command: Command,
    service_id: ServiceId,
    health: Option<super::health::HealthProbeRunner>,
    ports: super::ports::PortReservation,
    endpoints: Vec<crate::domain::ServiceEndpoint>,
}

impl AdapterRuntime for NativeProcessRuntime {
    fn runtime_info(&self) -> RuntimeInfo {
        self.info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn next_output(&self) -> Option<ProcessOutput> {
        self.output.lock().await.recv().await
    }

    fn dropped_output_bytes(&self) -> u64 {
        self.dropped_output_bytes.load(Ordering::Relaxed)
    }

    fn total_output_bytes(&self) -> u64 {
        self.total_output_bytes.load(Ordering::Relaxed)
    }

    async fn wait_for_exit(&self) -> Result<ProcessExit, AdapterError> {
        let status = self.child.lock().await.wait().await.map_err(|error| {
            AdapterError::new(
                self.service_id.clone(),
                AdapterOperation::Wait,
                process_io_error_kind(&error),
                format!("Failed waiting for native process to exit: {error}"),
                false,
            )
        })?;
        self.alive.store(false, Ordering::SeqCst);
        self.process_tree
            .cleanup_after_exit()
            .await
            .map_err(|error| {
                AdapterError::new(
                    self.service_id.clone(),
                    AdapterOperation::Wait,
                    process_io_error_kind(&error),
                    format!("Failed cleaning up managed process tree: {error}"),
                    false,
                )
            })?;
        self.ports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let readers = std::mem::take(&mut *self.output_readers.lock().await);
        let mut read_error = None;
        for reader in readers {
            match reader.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    read_error.get_or_insert(error);
                }
                Err(error) => {
                    read_error.get_or_insert_with(|| {
                        AdapterError::new(
                            self.service_id.clone(),
                            AdapterOperation::Wait,
                            AdapterErrorKind::Other,
                            format!("Process output reader failed: {error}"),
                            false,
                        )
                    });
                }
            };
        }
        if let Some(error) = read_error {
            return Err(error);
        }
        let exit = ProcessExit {
            code: status.code(),
            success: status.success(),
        };
        set_exit_code(&self.info, exit.code);
        Ok(exit)
    }
}

impl ServiceAdapter for NativeProcessAdapter {
    type Prepared = PreparedProcess;
    type Runtime = NativeProcessRuntime;

    fn kind(&self) -> AdapterKind {
        AdapterKind::NativeProcess
    }

    async fn validate(&self, service: &Service) -> Result<(), AdapterError> {
        validate_process(service)?;
        Ok(())
    }

    async fn prepare(&self, service: &Service) -> Result<Self::Prepared, AdapterError> {
        let validated = validate_process(service)?;

        let mut command = Command::new(validated.executable);
        command.args(service.command().arguments());
        command.kill_on_drop(true);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(working_directory) = validated.working_directory {
            command.current_dir(working_directory);
        }
        command.envs(validated.environment);
        configure_command(&mut command);

        Ok(PreparedProcess {
            command,
            service_id: service.id().clone(),
            health: service
                .health_check()
                .cloned()
                .map(|check| super::health::HealthProbeRunner::new(check, service.id()))
                .transpose()?,
            ports: super::ports::PortReservation::acquire(service.ports(), service.id())?,
            endpoints: service
                .ports()
                .iter()
                .map(|port| crate::domain::ServiceEndpoint {
                    host: port.host.to_string(),
                    port: port.port,
                })
                .collect(),
        })
    }

    async fn start(&self, mut prepared: Self::Prepared) -> Result<Self::Runtime, AdapterError> {
        let service_id = prepared.service_id;
        prepared.ports.release_sockets();
        let mut child = prepared.command.spawn().map_err(|error| {
            AdapterError::new(
                service_id.clone(),
                AdapterOperation::Start,
                process_io_error_kind(&error),
                format!("Failed to spawn native process: {error}"),
                false,
            )
        })?;
        let process_id = child.id();
        let process_tree = match ManagedProcessTree::attach(&mut child) {
            Ok(process_tree) => process_tree,
            Err(error) => {
                let kill_error = child.start_kill().err();
                let cleanup_error = match tokio::time::timeout(Duration::from_secs(1), child.wait())
                    .await
                {
                    Ok(Ok(_)) => None,
                    Ok(Err(cleanup_error)) => Some(cleanup_error.to_string()),
                    Err(_) => Some("Timed out reaping process after tree setup failed".to_owned()),
                };
                let cleanup_context = cleanup_error.map_or_else(String::new, |cleanup_error| {
                    format!("; cleanup failed: {cleanup_error}")
                });
                let kill_context = kill_error.map_or_else(String::new, |kill_error| {
                    format!("; initial process kill failed: {kill_error}")
                });
                return Err(AdapterError::new(
                    service_id,
                    AdapterOperation::Start,
                    process_io_error_kind(&error),
                    format!(
                        "Failed to establish managed process tree: {error}{kill_context}{cleanup_context}"
                    ),
                    false,
                ));
            }
        };
        let process_identity = ProcessIdentity {
            instance_id: NEXT_PROCESS_INSTANCE_ID.fetch_add(1, Ordering::Relaxed),
            process_id,
        };
        let stdout = child.stdout.take().ok_or_else(|| {
            AdapterError::new(
                service_id.clone(),
                AdapterOperation::Start,
                AdapterErrorKind::Other,
                "Native process stdout pipe was not created",
                false,
            )
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            AdapterError::new(
                service_id.clone(),
                AdapterOperation::Start,
                AdapterErrorKind::Other,
                "Native process stderr pipe was not created",
                false,
            )
        })?;
        let (output_sender, output_receiver) = mpsc::channel(OUTPUT_CHANNEL_CAPACITY);
        let dropped_output_bytes = Arc::new(AtomicU64::new(0));
        let total_output_bytes = Arc::new(AtomicU64::new(0));
        let output_readers = vec![
            spawn_output_reader(
                stdout,
                OutputStream::Stdout,
                output_sender.clone(),
                dropped_output_bytes.clone(),
                total_output_bytes.clone(),
                service_id.clone(),
            ),
            spawn_output_reader(
                stderr,
                OutputStream::Stderr,
                output_sender,
                dropped_output_bytes.clone(),
                total_output_bytes.clone(),
                service_id.clone(),
            ),
        ];

        Ok(NativeProcessRuntime {
            alive: AtomicBool::new(true),
            health: prepared.health,
            child: tokio::sync::Mutex::new(child),
            process_tree,
            ports: Mutex::new(Some(prepared.ports)),
            info: Mutex::new(RuntimeInfo {
                process_id,
                process_identity: Some(process_identity),
                endpoints: prepared.endpoints,
                exit_code: None,
            }),
            output: tokio::sync::Mutex::new(output_receiver),
            output_readers: tokio::sync::Mutex::new(output_readers),
            dropped_output_bytes,
            total_output_bytes,
            service_id,
        })
    }

    async fn health_check(
        &self,
        runtime: &Self::Runtime,
    ) -> Result<Option<HealthStatus>, AdapterError> {
        let Some(probe) = &runtime.health else {
            return Ok(None);
        };
        if let Ok(mut child) = runtime.child.try_lock() {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    runtime.alive.store(false, Ordering::SeqCst);
                    set_exit_code(&runtime.info, exit.code());
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(AdapterError::new(
                        runtime.service_id.clone(),
                        AdapterOperation::HealthCheck,
                        AdapterErrorKind::Io,
                        "Could not inspect the managed process",
                        true,
                    ));
                }
            }
        }
        if !runtime.alive.load(Ordering::SeqCst) {
            return Ok(Some(HealthStatus::Unhealthy("process_exited".to_owned())));
        }
        let result = probe.run(&runtime.service_id).await?;
        if !runtime.alive.load(Ordering::SeqCst) {
            return Ok(Some(HealthStatus::Unhealthy("process_exited".to_owned())));
        }
        Ok(Some(result))
    }

    async fn stop(&self, runtime: &Self::Runtime, timeout: Duration) -> Result<(), AdapterError> {
        let service_id = runtime.service_id.clone();
        let mut child = runtime.child.lock().await;
        let status = runtime
            .process_tree
            .terminate(&mut child, timeout)
            .await
            .map_err(|error| {
                AdapterError::new(
                    service_id.clone(),
                    AdapterOperation::Stop,
                    if error.kind() == io::ErrorKind::TimedOut {
                        AdapterErrorKind::Timeout
                    } else {
                        process_io_error_kind(&error)
                    },
                    format!("Failed to stop managed process tree: {error}"),
                    error.kind() == io::ErrorKind::TimedOut,
                )
            })?;
        runtime.alive.store(false, Ordering::SeqCst);
        runtime
            .ports
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        set_exit_code(&runtime.info, status.code());
        Ok(())
    }
}

fn spawn_output_reader<R>(
    mut reader: R,
    stream: OutputStream,
    sender: mpsc::Sender<ProcessOutput>,
    dropped_output_bytes: Arc<AtomicU64>,
    total_output_bytes: Arc<AtomicU64>,
    service_id: ServiceId,
) -> JoinHandle<Result<(), AdapterError>>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut buffer = vec![0; OUTPUT_READ_BUFFER_SIZE];
        loop {
            let bytes_read = reader.read(&mut buffer).await.map_err(|error| {
                AdapterError::new(
                    service_id.clone(),
                    AdapterOperation::Wait,
                    process_io_error_kind(&error),
                    format!("Failed reading native process {stream:?}: {error}"),
                    false,
                )
            })?;
            if bytes_read == 0 {
                return Ok(());
            }
            total_output_bytes.fetch_add(bytes_read as u64, Ordering::Relaxed);

            let output = ProcessOutput {
                stream,
                bytes: buffer[..bytes_read].to_vec(),
            };
            if let Err(error) = sender.try_send(output) {
                dropped_output_bytes
                    .fetch_add(error.into_inner().bytes.len() as u64, Ordering::Relaxed);
            }
        }
    })
}

struct ValidatedProcess {
    executable: PathBuf,
    working_directory: Option<PathBuf>,
    environment: Vec<(String, String)>,
}

fn validate_process(service: &Service) -> Result<ValidatedProcess, AdapterError> {
    if service.adapter() != &AdapterKind::NativeProcess {
        return Err(AdapterError::new(
            service.id().clone(),
            AdapterOperation::Validate,
            AdapterErrorKind::InvalidConfiguration,
            "Service adapter kind does not match native process adapter",
            false,
        ));
    }

    service.validate().map_err(|error| {
        AdapterError::new(
            service.id().clone(),
            AdapterOperation::Validate,
            AdapterErrorKind::InvalidConfiguration,
            format!("Invalid service configuration: {error}"),
            false,
        )
    })?;

    let mut environment = Vec::with_capacity(service.environment().len());
    let mut environment_names = HashSet::with_capacity(service.environment().len());
    let mut path_override = None;
    for (name, value) in service.environment() {
        let normalized_name = normalized_environment_name(name);
        if !environment_names.insert(normalized_name) {
            return Err(AdapterError::new(
                service.id().clone(),
                AdapterOperation::Validate,
                AdapterErrorKind::InvalidConfiguration,
                format!("Duplicate environment variable name: {name}"),
                false,
            ));
        }

        match value {
            crate::domain::EnvironmentValue::Literal(value) if !value.contains('\0') => {
                if is_path_variable(name) {
                    path_override = Some(value.clone().into());
                }
                environment.push((name.clone(), value.clone()));
            }
            crate::domain::EnvironmentValue::Literal(_) => {
                return Err(AdapterError::new(
                    service.id().clone(),
                    AdapterOperation::Validate,
                    AdapterErrorKind::InvalidConfiguration,
                    format!("Environment variable {name} contains a null character"),
                    false,
                ));
            }
            crate::domain::EnvironmentValue::SecretRef(_) => {
                return Err(AdapterError::new(
                    service.id().clone(),
                    AdapterOperation::Validate,
                    AdapterErrorKind::Unsupported,
                    format!("Secret reference for environment variable {name} cannot be resolved"),
                    false,
                ));
            }
        }
    }

    let working_directory = service
        .working_directory()
        .map(|path| validate_working_directory(service, path))
        .transpose()?;
    let executable = resolve_executable(service, working_directory.as_deref(), path_override)?;

    Ok(ValidatedProcess {
        executable,
        working_directory,
        environment,
    })
}

fn validate_working_directory(service: &Service, path: &Path) -> Result<PathBuf, AdapterError> {
    let canonical_path = fs::canonicalize(path).map_err(|error| {
        AdapterError::new(
            service.id().clone(),
            AdapterOperation::Validate,
            match error.kind() {
                io::ErrorKind::PermissionDenied => AdapterErrorKind::PermissionDenied,
                io::ErrorKind::NotFound => AdapterErrorKind::InvalidConfiguration,
                _ => AdapterErrorKind::Io,
            },
            format!("Working directory is invalid or inaccessible: {error}"),
            false,
        )
    })?;

    if !canonical_path.is_dir() {
        return Err(AdapterError::new(
            service.id().clone(),
            AdapterOperation::Validate,
            AdapterErrorKind::InvalidConfiguration,
            "Working directory must be a directory",
            false,
        ));
    }

    Ok(canonical_path)
}

fn resolve_executable(
    service: &Service,
    working_directory: Option<&Path>,
    path_override: Option<std::ffi::OsString>,
) -> Result<PathBuf, AdapterError> {
    let executable = service.command().executable();
    let is_path = executable
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
        || executable.components().count() > 1;

    if is_path {
        let path = if executable.is_absolute() {
            executable.to_owned()
        } else {
            let base_directory = match working_directory {
                Some(directory) => directory.to_owned(),
                None => env::current_dir().map_err(|error| {
                    AdapterError::new(
                        service.id().clone(),
                        AdapterOperation::Validate,
                        AdapterErrorKind::Io,
                        format!("Could not resolve executable path: {error}"),
                        false,
                    )
                })?,
            };
            base_directory.join(executable)
        };
        return validate_executable_file(service, &path);
    }

    let mut permission_denied = false;
    for directory in executable_search_paths(path_override, working_directory, service)? {
        for candidate in executable_candidates(&directory, executable) {
            match fs::metadata(&candidate) {
                Ok(metadata) if metadata.is_file() => {
                    if !is_executable(&metadata) {
                        permission_denied = true;
                        continue;
                    }
                    return fs::canonicalize(candidate).map_err(|error| {
                        AdapterError::new(
                            service.id().clone(),
                            AdapterOperation::Validate,
                            process_io_error_kind(&error),
                            format!("Could not resolve executable: {error}"),
                            false,
                        )
                    });
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    permission_denied = true;
                }
                Err(error) => {
                    return Err(AdapterError::new(
                        service.id().clone(),
                        AdapterOperation::Validate,
                        AdapterErrorKind::Io,
                        format!("Could not inspect executable candidate: {error}"),
                        false,
                    ));
                }
            }
        }
    }

    Err(AdapterError::new(
        service.id().clone(),
        AdapterOperation::Validate,
        if permission_denied {
            AdapterErrorKind::PermissionDenied
        } else {
            AdapterErrorKind::ExecutableNotFound
        },
        format!("Executable is not available: {}", executable.display()),
        false,
    ))
}

fn validate_executable_file(service: &Service, path: &Path) -> Result<PathBuf, AdapterError> {
    let mut permission_denied = false;
    let mut not_file = false;
    for candidate in executable_path_candidates(path) {
        match fs::metadata(&candidate) {
            Ok(metadata) if !metadata.is_file() => not_file = true,
            Ok(metadata) if !is_executable(&metadata) => permission_denied = true,
            Ok(_) => {
                return fs::canonicalize(candidate).map_err(|error| {
                    AdapterError::new(
                        service.id().clone(),
                        AdapterOperation::Validate,
                        process_io_error_kind(&error),
                        format!("Could not resolve executable: {error}"),
                        false,
                    )
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(AdapterError::new(
                    service.id().clone(),
                    AdapterOperation::Validate,
                    process_io_error_kind(&error),
                    format!("Could not inspect executable: {error}"),
                    false,
                ));
            }
        }
    }

    let (kind, message) = if permission_denied {
        (
            AdapterErrorKind::PermissionDenied,
            "Executable file does not have execute permission",
        )
    } else if not_file {
        (
            AdapterErrorKind::InvalidConfiguration,
            "Executable path must refer to a file",
        )
    } else {
        (
            AdapterErrorKind::ExecutableNotFound,
            "Executable file was not found",
        )
    };
    Err(AdapterError::new(
        service.id().clone(),
        AdapterOperation::Validate,
        kind,
        message,
        false,
    ))
}

fn executable_search_paths(
    path_override: Option<std::ffi::OsString>,
    working_directory: Option<&Path>,
    service: &Service,
) -> Result<Vec<PathBuf>, AdapterError> {
    #[cfg(windows)]
    let path_override_was_set = path_override.is_some();
    let inherited_path = env::var_os("PATH");
    let mut paths: Vec<PathBuf> = path_override
        .or_else(|| inherited_path.clone())
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();

    #[cfg(unix)]
    if paths.is_empty() && env::var_os("PATH").is_none() {
        paths.extend([PathBuf::from("/bin"), PathBuf::from("/usr/bin")]);
    }

    #[cfg(windows)]
    {
        if let Ok(executable) = env::current_exe()
            && let Some(directory) = executable.parent()
        {
            paths.push(directory.to_owned());
        }
        if let Some(system_root) = env::var_os("SystemRoot") {
            paths.push(PathBuf::from(&system_root).join("System32"));
            paths.push(PathBuf::from(&system_root));
        }
        if path_override_was_set && let Some(parent_path) = inherited_path {
            paths.extend(env::split_paths(&parent_path));
        }
    }

    paths.retain(|path| !path.as_os_str().is_empty());
    let base_directory = match working_directory {
        Some(directory) => directory.to_owned(),
        None => env::current_dir().map_err(|error| {
            AdapterError::new(
                service.id().clone(),
                AdapterOperation::Validate,
                AdapterErrorKind::Io,
                format!("Could not resolve executable search path: {error}"),
                false,
            )
        })?,
    };

    Ok(paths
        .into_iter()
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                base_directory.join(path)
            }
        })
        .collect())
}

fn executable_candidates(directory: &Path, executable: &Path) -> Vec<PathBuf> {
    executable_path_candidates(&directory.join(executable))
}

fn executable_path_candidates(path: &Path) -> Vec<PathBuf> {
    let direct = path.to_owned();
    let mut candidates = vec![direct.clone()];

    #[cfg(windows)]
    if path.extension().is_none() {
        let mut with_extension = direct;
        with_extension.set_extension("exe");
        candidates.push(with_extension);
    }

    candidates
}

#[cfg(windows)]
fn normalized_environment_name(name: &str) -> String {
    name.to_ascii_uppercase()
}

#[cfg(not(windows))]
fn normalized_environment_name(name: &str) -> String {
    name.to_owned()
}

#[cfg(windows)]
fn is_path_variable(name: &str) -> bool {
    name.eq_ignore_ascii_case("PATH")
}

#[cfg(not(windows))]
fn is_path_variable(name: &str) -> bool {
    name == "PATH"
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;

    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &fs::Metadata) -> bool {
    true
}

fn set_exit_code(info: &Mutex<RuntimeInfo>, exit_code: Option<i32>) {
    info.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .exit_code = exit_code;
}

fn process_io_error_kind(error: &io::Error) -> AdapterErrorKind {
    match error.kind() {
        io::ErrorKind::NotFound => AdapterErrorKind::ExecutableNotFound,
        io::ErrorKind::PermissionDenied => AdapterErrorKind::PermissionDenied,
        _ => AdapterErrorKind::Io,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::domain::{CommandSpec, EnvironmentValue, SecretReference, Service};

    fn service(executable: impl Into<std::path::PathBuf>, arguments: Vec<String>) -> Service {
        configured_service(executable, arguments, None, BTreeMap::new())
    }

    fn configured_service(
        executable: impl Into<std::path::PathBuf>,
        arguments: Vec<String>,
        working_directory: Option<PathBuf>,
        environment: BTreeMap<String, EnvironmentValue>,
    ) -> Service {
        Service::new(
            ServiceId::new("native-process-test").expect("service ID should be valid"),
            "Native process test",
            AdapterKind::NativeProcess,
            CommandSpec::new(executable, arguments).expect("command should be valid"),
            working_directory,
            environment,
            true,
            Vec::new(),
        )
        .expect("service should be valid")
    }

    #[tokio::test]
    async fn spawns_with_separate_arguments_and_stops_child() {
        let working_directory =
            std::env::temp_dir().join(format!("devdeck-process-cwd-{}", std::process::id()));
        std::fs::create_dir_all(&working_directory).expect("working directory should be created");
        let working_directory = std::fs::canonicalize(working_directory)
            .expect("working directory should canonicalize");
        let service = configured_service(
            std::env::current_exe().expect("test executable should be available"),
            vec![
                "--exact".to_owned(),
                "infrastructure::native_process::tests::child_process_helper".to_owned(),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
            Some(working_directory.clone()),
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_CWD".to_owned(),
                    EnvironmentValue::Literal(working_directory.to_string_lossy().into_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_VALUE".to_owned(),
                    EnvironmentValue::Literal("separate-env".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
            ]),
        );
        let adapter = NativeProcessAdapter;
        let prepared = adapter
            .prepare(&service)
            .await
            .expect("native process should prepare");

        let runtime = adapter
            .start(prepared)
            .await
            .expect("native process should start");
        let process_id = runtime
            .runtime_info()
            .process_id
            .expect("started process should have an ID");

        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(runtime.child.lock().await.try_wait().unwrap().is_none());
        assert_eq!(adapter.health_check(&runtime).await.unwrap(), None);

        adapter
            .stop(&runtime, Duration::from_secs(5))
            .await
            .expect("native process should stop");
        assert!(runtime.child.lock().await.try_wait().unwrap().is_some());
        assert_eq!(runtime.runtime_info().process_id, Some(process_id));
        std::fs::remove_dir(working_directory).expect("working directory should be removable");
    }

    #[tokio::test]
    async fn process_alive_health_follows_owned_process_stop_and_exit() {
        let service = configured_service(
            std::env::current_exe().expect("test executable"),
            vec![
                "--exact".to_owned(),
                "infrastructure::native_process::tests::child_process_helper".to_owned(),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
            None,
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_HOLD_MS".to_owned(),
                    EnvironmentValue::Literal("100".to_owned()),
                ),
            ]),
        )
        .with_health_check(Some(crate::domain::HealthCheck {
            probe: crate::domain::HealthProbe::ProcessAlive {},
            interval_ms: 100,
            timeout_ms: 500,
            retries: 0,
        }))
        .expect("health configuration");
        let adapter = NativeProcessAdapter;
        let runtime = adapter
            .start(adapter.prepare(&service).await.expect("prepare"))
            .await
            .expect("start");
        assert_eq!(
            adapter.health_check(&runtime).await.expect("alive"),
            Some(HealthStatus::Healthy)
        );
        adapter
            .stop(&runtime, Duration::from_secs(3))
            .await
            .expect("stop");
        assert_eq!(
            adapter.health_check(&runtime).await.expect("stopped"),
            Some(HealthStatus::Unhealthy("process_exited".to_owned()))
        );
        runtime.wait_for_exit().await.expect("join stopped process");
        let runtime = adapter
            .start(adapter.prepare(&service).await.expect("prepare"))
            .await
            .expect("start");
        runtime.wait_for_exit().await.expect("natural exit");
        assert_eq!(
            adapter.health_check(&runtime).await.expect("exited"),
            Some(HealthStatus::Unhealthy("process_exited".to_owned()))
        );
    }

    #[tokio::test]
    async fn stops_managed_descendants_without_stopping_unrelated_processes() {
        let executable = std::env::current_exe().expect("test executable should be available");
        let helper_arguments = vec![
            "--exact".to_owned(),
            "infrastructure::native_process::tests::child_process_helper".to_owned(),
            "--ignored".to_owned(),
            "--nocapture".to_owned(),
        ];
        let managed_service = configured_service(
            executable.clone(),
            helper_arguments.clone(),
            None,
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_SPAWN_DESCENDANT".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
            ]),
        );
        let unrelated_service = configured_service(
            executable,
            helper_arguments,
            None,
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_HOLD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
            ]),
        );
        let adapter = NativeProcessAdapter;
        let managed = adapter
            .start(
                adapter
                    .prepare(&managed_service)
                    .await
                    .expect("managed process should prepare"),
            )
            .await
            .expect("managed process should start");
        let unrelated = adapter
            .start(
                adapter
                    .prepare(&unrelated_service)
                    .await
                    .expect("unrelated process should prepare"),
            )
            .await
            .expect("unrelated process should start");
        let mut output = Vec::new();
        let descendant_started = tokio::time::timeout(Duration::from_secs(5), async {
            while !String::from_utf8_lossy(&output).contains("managed-descendant-ready:") {
                let next = managed
                    .next_output()
                    .await
                    .expect("managed helper should report descendant startup");
                output.extend(next.bytes);
            }
        })
        .await;
        if descendant_started.is_err() {
            let _ = adapter.stop(&managed, Duration::from_secs(3)).await;
            let _ = adapter.stop(&unrelated, Duration::from_secs(3)).await;
        }
        descendant_started.expect("managed descendant should start promptly");

        adapter
            .stop(&managed, Duration::from_secs(3))
            .await
            .expect("managed process tree should stop");
        let managed_exit =
            tokio::time::timeout(Duration::from_secs(3), managed.wait_for_exit()).await;
        if managed_exit.is_err() {
            let _ = adapter.stop(&unrelated, Duration::from_secs(3)).await;
        }
        managed_exit
            .expect("managed process tree output should close promptly")
            .expect("managed process tree should exit");
        assert!(unrelated.child.lock().await.try_wait().unwrap().is_none());
        adapter
            .stop(&unrelated, Duration::from_secs(3))
            .await
            .expect("unrelated process should remain stoppable");
        unrelated
            .wait_for_exit()
            .await
            .expect("unrelated process should exit");
    }

    #[tokio::test]
    async fn streams_stdout_and_stderr_separately() {
        let service = configured_service(
            std::env::current_exe().expect("test executable should be available"),
            vec![
                "--exact".to_owned(),
                "infrastructure::native_process::tests::child_process_helper".to_owned(),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
            None,
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
                    EnvironmentValue::Literal("small".to_owned()),
                ),
            ]),
        );
        let adapter = NativeProcessAdapter;
        let runtime = adapter
            .start(
                adapter
                    .prepare(&service)
                    .await
                    .expect("process should prepare"),
            )
            .await
            .expect("process should start");
        assert!(
            runtime
                .wait_for_exit()
                .await
                .expect("process should exit")
                .success
        );

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        while let Some(output) = runtime.next_output().await {
            match output.stream {
                OutputStream::Stdout => stdout.extend(output.bytes),
                OutputStream::Stderr => stderr.extend(output.bytes),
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
        assert_eq!(runtime.dropped_output_bytes(), 0);
        assert_eq!(
            runtime.total_output_bytes(),
            (stdout.len() + stderr.len()) as u64
        );
    }

    #[tokio::test]
    async fn bounds_buffer_and_drains_large_process_output() {
        let service = configured_service(
            std::env::current_exe().expect("test executable should be available"),
            vec![
                "--exact".to_owned(),
                "infrastructure::native_process::tests::child_process_helper".to_owned(),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
            None,
            BTreeMap::from([
                (
                    "DEVDECK_PROCESS_TEST_CHILD".to_owned(),
                    EnvironmentValue::Literal("1".to_owned()),
                ),
                (
                    "DEVDECK_PROCESS_TEST_OUTPUT".to_owned(),
                    EnvironmentValue::Literal("large".to_owned()),
                ),
            ]),
        );
        let adapter = NativeProcessAdapter;
        let runtime = adapter
            .start(
                adapter
                    .prepare(&service)
                    .await
                    .expect("process should prepare"),
            )
            .await
            .expect("process should start");
        assert!(
            runtime
                .wait_for_exit()
                .await
                .expect("process should exit")
                .success
        );

        let mut buffered_bytes = 0;
        while let Some(output) = runtime.next_output().await {
            buffered_bytes += output.bytes.len() as u64;
        }
        assert!(runtime.dropped_output_bytes() > 0);
        assert_eq!(
            buffered_bytes + runtime.dropped_output_bytes(),
            runtime.total_output_bytes()
        );
        assert!(buffered_bytes <= (OUTPUT_CHANNEL_CAPACITY * OUTPUT_READ_BUFFER_SIZE) as u64);
        assert!(runtime.total_output_bytes() >= (2 * 2 * 1024 * 1024) as u64);
    }

    #[tokio::test]
    #[ignore]
    async fn child_process_helper() {
        if std::env::var_os("DEVDECK_PROCESS_TEST_CHILD").is_some() {
            if let Some(expected_directory) = std::env::var_os("DEVDECK_PROCESS_TEST_CWD") {
                assert_eq!(
                    fs::canonicalize(
                        std::env::current_dir()
                            .expect("child working directory should be readable")
                    )
                    .expect("child working directory should canonicalize"),
                    PathBuf::from(expected_directory)
                );
            }
            if let Some(expected_value) = std::env::var_os("DEVDECK_PROCESS_TEST_VALUE") {
                assert_eq!(expected_value, "separate-env");
            }
            if std::env::var_os("DEVDECK_PROCESS_TEST_FAIL").is_some() {
                std::process::exit(17);
            }
            if std::env::var_os("DEVDECK_PROCESS_TEST_SPAWN_DESCENDANT").is_some()
                && std::env::var_os("DEVDECK_PROCESS_TEST_DESCENDANT").is_none()
            {
                use std::io::Write;

                let mut child = std::process::Command::new(
                    std::env::current_exe().expect("test executable should be available"),
                )
                .args([
                    "--exact",
                    "infrastructure::native_process::tests::child_process_helper",
                    "--ignored",
                    "--nocapture",
                ])
                .env("DEVDECK_PROCESS_TEST_CHILD", "1")
                .env("DEVDECK_PROCESS_TEST_HOLD", "1")
                .env(
                    "DEVDECK_PROCESS_TEST_HOLD_MS",
                    std::env::var("DEVDECK_PROCESS_TEST_DESCENDANT_HOLD_MS")
                        .unwrap_or_else(|_| "5000".to_owned()),
                )
                .env("DEVDECK_PROCESS_TEST_DESCENDANT", "1")
                .spawn()
                .expect("managed descendant should spawn");
                println!("managed-descendant-ready:{}", child.id());
                std::io::stdout()
                    .flush()
                    .expect("descendant marker should flush");
                let _ = child.wait();
            }
            if let Some(output) = std::env::var_os("DEVDECK_PROCESS_TEST_OUTPUT") {
                use std::io::Write;

                match output.to_string_lossy().as_ref() {
                    "small" => {
                        std::io::stdout()
                            .write_all(b"stdout marker\n")
                            .expect("stdout should be writable");
                        std::io::stderr()
                            .write_all(b"stderr marker\n")
                            .expect("stderr should be writable");
                    }
                    "ansi-split" => {
                        for part in [
                            b"\x1b[3".as_slice(),
                            b"1;1mnative styled\x1b[0m\nAPI_TO".as_slice(),
                            b"KEN=private-native-value\n".as_slice(),
                            b"\x1b]52;c;private-clipboard\x07safe after control\nlast partial"
                                .as_slice(),
                        ] {
                            std::io::stdout()
                                .write_all(part)
                                .expect("stdout should be writable");
                            std::io::stdout().flush().expect("stdout should flush");
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        std::io::stderr()
                            .write_all(b"plain stderr\n")
                            .expect("stderr should be writable");
                    }
                    "large" => {
                        let chunk = vec![b'x'; OUTPUT_READ_BUFFER_SIZE];
                        for _ in 0..512 {
                            std::io::stdout()
                                .write_all(&chunk)
                                .expect("stdout should be writable");
                            std::io::stderr()
                                .write_all(&chunk)
                                .expect("stderr should be writable");
                        }
                    }
                    _ => {}
                }
            }
            if let Ok(mode) = std::env::var("DEVDECK_PROCESS_TEST_SHUTDOWN") {
                use std::io::Write;

                #[cfg(windows)]
                let mut stop_signal = tokio::signal::windows::ctrl_break()
                    .expect("test process should register CTRL_BREAK handler");
                #[cfg(unix)]
                let mut stop_signal =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                        .expect("test process should register SIGTERM handler");

                println!("shutdown-ready");
                std::io::stdout()
                    .flush()
                    .expect("shutdown marker should flush");
                if mode == "ignore" {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                } else {
                    assert_eq!(mode, "graceful");
                    tokio::time::timeout(Duration::from_secs(20), stop_signal.recv())
                        .await
                        .expect("managed process should receive shutdown")
                        .expect("shutdown signal stream should remain open");
                    println!("graceful-stop");
                    std::io::stdout()
                        .flush()
                        .expect("graceful stop marker should flush");
                }
                return;
            }
            if let Ok(delay) = std::env::var("DEVDECK_PROCESS_TEST_FAIL_AFTER_MS") {
                let delay = delay
                    .parse()
                    .expect("test failure delay should be milliseconds");
                tokio::time::sleep(Duration::from_millis(delay)).await;
                std::process::exit(17);
            }
            if std::env::var_os("DEVDECK_PROCESS_TEST_HOLD").is_some() {
                let listener = if let Ok(address) = std::env::var("DEVDECK_PROCESS_TEST_LISTEN") {
                    let delay = std::env::var("DEVDECK_PROCESS_TEST_LISTEN_DELAY_MS")
                        .ok()
                        .and_then(|value| value.parse::<u64>().ok())
                        .unwrap_or(0);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    Some(
                        tokio::net::TcpListener::bind(address)
                            .await
                            .expect("test service should bind its declared port"),
                    )
                } else {
                    None
                };
                let hold_duration = std::env::var("DEVDECK_PROCESS_TEST_HOLD_MS")
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(Duration::from_millis)
                    .unwrap_or(Duration::from_secs(30));
                tokio::time::sleep(hold_duration).await;
                drop(listener);
            }
        }
    }

    #[tokio::test]
    async fn reports_missing_executable_as_structured_error() {
        let missing_executable =
            std::env::temp_dir().join(format!("devdeck-missing-executable-{}", std::process::id()));
        let service = service(missing_executable, Vec::new());
        let adapter = NativeProcessAdapter;
        let error = adapter.validate(&service).await.unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::ExecutableNotFound);
        assert_eq!(error.service_id, *service.id());
    }

    #[tokio::test]
    async fn rejects_invalid_working_directory() {
        let missing_directory =
            std::env::temp_dir().join(format!("devdeck-missing-cwd-{}", std::process::id()));
        let service = configured_service(
            std::env::current_exe().expect("test executable should be available"),
            Vec::new(),
            Some(missing_directory),
            BTreeMap::new(),
        );

        let error = NativeProcessAdapter.validate(&service).await.unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidConfiguration);

        let file_path = std::env::current_exe().expect("test executable should be available");
        let service = configured_service(
            file_path.clone(),
            Vec::new(),
            Some(file_path),
            BTreeMap::new(),
        );
        let error = NativeProcessAdapter.validate(&service).await.unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidConfiguration);
    }

    #[tokio::test]
    async fn rejects_invalid_environment_values_and_unresolved_secret_references() {
        let executable = std::env::current_exe().expect("test executable should be available");
        let invalid_value = configured_service(
            executable.clone(),
            Vec::new(),
            None,
            BTreeMap::from([(
                "INVALID_VALUE".to_owned(),
                EnvironmentValue::Literal("value\0with-null".to_owned()),
            )]),
        );
        let error = NativeProcessAdapter
            .validate(&invalid_value)
            .await
            .unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidConfiguration);

        let secret_reference = configured_service(
            executable,
            Vec::new(),
            None,
            BTreeMap::from([(
                "TOKEN".to_owned(),
                EnvironmentValue::SecretRef(
                    SecretReference::new("token").expect("secret reference should be valid"),
                ),
            )]),
        );
        let error = NativeProcessAdapter
            .validate(&secret_reference)
            .await
            .unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::Unsupported);
    }

    #[tokio::test]
    async fn resolves_bare_executable_from_configured_path() {
        let executable = std::env::current_exe().expect("test executable should be available");
        let directory = executable
            .parent()
            .expect("test executable should have a parent directory");
        let filename = executable
            .file_name()
            .expect("test executable should have a filename")
            .to_string_lossy()
            .into_owned();
        let service = configured_service(
            filename,
            Vec::new(),
            None,
            BTreeMap::from([(
                "PATH".to_owned(),
                EnvironmentValue::Literal(directory.to_string_lossy().into_owned()),
            )]),
        );

        NativeProcessAdapter
            .validate(&service)
            .await
            .expect("executable should resolve from configured PATH");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn rejects_case_insensitive_duplicate_environment_names() {
        let service = configured_service(
            std::env::current_exe().expect("test executable should be available"),
            Vec::new(),
            None,
            BTreeMap::from([
                (
                    "PATH".to_owned(),
                    EnvironmentValue::Literal("first".to_owned()),
                ),
                (
                    "Path".to_owned(),
                    EnvironmentValue::Literal("second".to_owned()),
                ),
            ]),
        );

        let error = NativeProcessAdapter.validate(&service).await.unwrap_err();
        assert_eq!(error.kind, AdapterErrorKind::InvalidConfiguration);
    }
}
