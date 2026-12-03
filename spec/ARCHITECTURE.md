# DevDeck — Technical Architecture

**Version:** 0.1.0  
**Status:** Initial Architecture  
**Runtime:** Tauri 2  
**Core Language:** Rust  
**Frontend:** React + TypeScript

## 1. Architectural Principles

- Modular monolithic architecture.
- Rust-based execution engine.
- Asynchronous process orchestration.
- Adapter-based integrations.
- Event-driven UI communication.
- OS-specific process management abstractions.
- Local-first persistence.
- Typed configuration and IPC contracts.

Avoid introducing microservices or a separate local backend server. The application should operate as a single desktop application.

## 2. Technology Decisions

| Component | Technology |
|---|---|
| Desktop runtime | Tauri 2 |
| Backend | Rust |
| Async runtime | Tokio |
| Frontend | React + TypeScript |
| Build tool | Vite |
| Styling | Tailwind CSS |
| UI components | shadcn/ui |
| Database | SQLite |
| Database access | SQLx |
| Configuration | YAML + Serde |
| Schema validation | JSON Schema |
| Application logging | tracing |
| Secret storage | OS Keychain |
| Terminal output rendering | Custom log viewer with ANSI support |
| Testing | Rust tests + frontend tests |

Dependency selection must consider current maintenance, cross-platform support, licensing, and security before implementation.

## 3. Application Layers

### Presentation Layer
Responsible for:
- Dashboard.
- Project selection.
- Service configuration.
- Process controls.
- Log visualization.
- Diagnostics.
- Settings.

The frontend must not execute operating system commands directly.

### Application Layer
Responsible for:
- Use-case execution.
- Project lifecycle.
- Service orchestration.
- State coordination.
- Configuration validation.
- Execution policies.

### Domain Layer
Contains:
- Project entities.
- Service entities.
- Dependency graph.
- Lifecycle state definitions.
- Adapter contracts.
- Health check contracts.
- Diagnostic models.

Must remain independent from frontend and OS-specific implementation details.

### Infrastructure Layer
Responsible for:
- Native process spawning.
- Process tree termination.
- SSH execution.
- Tunnel management.
- Filesystem access.
- SQLite persistence.
- Credential storage.
- Log persistence.

## 4. Core Domain Models

### Project
- id
- name
- root_path
- configuration_path
- created_at
- updated_at

### Service
- id
- project_id
- name
- adapter_type
- enabled
- execution_config
- environment
- dependencies
- health_check
- restart_policy

### ProcessHandle
- process_id
- operating_system
- native_pid
- started_at
- execution_state

### ServiceRuntime
- service_id
- lifecycle_state
- process_handle
- health_state
- last_exit_code
- last_error
- last_started_at

### Diagnostic
- id
- service_id
- error_category
- severity
- message
- evidence
- suggested_actions
- created_at

## 5. Service Lifecycle

Implement a centralized state machine.

States:
- Stopped
- Preparing
- Starting
- Running
- Ready
- Degraded
- Stopping
- Failed
- Unknown

All transitions must be validated.

The process manager owns native process handles. The orchestrator owns dependency ordering and execution policy. The health monitor owns readiness evaluation.

These responsibilities must not be mixed.

## 6. Orchestration Engine

Represent dependencies using a directed acyclic graph.

Startup:
1. Validate configuration.
2. Build dependency graph.
3. Detect cycles.
4. Determine execution order.
5. Start independent services concurrently.
6. Wait for readiness.
7. Start dependent services.
8. Report overall project status.

Shutdown:
1. Identify active services.
2. Reverse dependency ordering.
3. Stop dependent services first.
4. Stop their dependencies.
5. Confirm process termination.
6. Report remaining processes.

Failed dependencies must prevent dependent services from starting.

Use configurable concurrency limits and startup timeouts.

## 7. Process Execution

Use Tokio for asynchronous orchestration.

Process execution must support:
- Executable path.
- Arguments.
- Working directory.
- Environment variables.
- stdout streaming.
- stderr streaming.
- Exit code monitoring.
- Cancellation.
- Process tree termination.

Avoid invoking a shell unless explicitly configured.

Platform implementation:

### Windows
- Native process spawning.
- Windows Job Objects for process tree management.
- PowerShell and CMD integration through explicit shell configuration.

### Linux
- Native process spawning.
- Process groups.
- Signal-based termination.

### macOS
- Native process spawning.
- Process groups.
- Signal-based termination.

All implementations must satisfy a common process manager interface.

## 8. Adapter System

Initial adapters:

### Native Process Adapter
Runs ordinary executables.

Examples:
- bun
- node
- dotnet
- cargo
- python
- go
- npm

### SSH Adapter
Manages SSH connections and forwarding.

Examples:
- Local forwarding.
- Remote forwarding.
- Dynamic forwarding.

### Custom Command Adapter
Allows custom external tools to be managed through the same lifecycle.

Future adapters:
- Docker.
- Docker Compose.
- Database tooling.
- Cloudflare Tunnel.
- Other development infrastructure integrations.

Adapters must use typed contracts and return structured errors.

## 9. Health Monitoring

Initial checks:
- Process alive.
- TCP connection.
- HTTP request.
- Custom executable check.

Health results:
- Healthy.
- Unhealthy.
- Degraded.
- Unknown.

Health checks must have configurable intervals, timeout limits, and retry policies.

A service without a health check must use an explicit readiness policy. Running must not automatically imply Ready.

## 10. Log Architecture

Log pipeline:

Native Process
→ stdout/stderr readers
→ Log Event Normalizer
→ Event Bus
→ UI Log Viewer
→ Rotating File Storage

Log events should contain:
- Event ID.
- Project ID.
- Service ID.
- Timestamp.
- Stream type.
- Raw content.
- Parsed ANSI metadata.

Implement bounded buffering and backpressure handling.

Do not allow an excessively noisy service to exhaust application memory.

Use configurable file size and retention policies.

## 11. IPC Architecture

Use typed Tauri commands for request-response operations.

Examples:
- create_project
- list_projects
- update_project
- create_service
- start_service
- stop_service
- restart_service
- run_project
- stop_project
- get_service_status
- get_diagnostics

Use Tauri events for asynchronous updates.

Examples:
- service-state-changed
- process-output
- process-exited
- health-status-changed
- diagnostic-created
- project-execution-completed

Events must include project and service identifiers.

The frontend must handle dropped or delayed events through status reconciliation.

## 12. Configuration Architecture

Use versioned YAML configuration.

Requirements:
- Strict schema validation.
- Unknown field handling.
- Environment interpolation.
- Secret references.
- Relative path resolution.
- Dependency validation.
- Import/export.
- Migration support.

Never evaluate YAML as executable code.

Do not store secrets directly in configuration files.

## 13. Persistence Architecture

SQLite stores:
- Projects.
- Service metadata.
- Execution history.
- Diagnostic history.
- Application settings.
- Configuration metadata.

YAML stores portable project configurations.

The filesystem stores rotating process logs.

The OS credential manager stores sensitive credentials.

Database migrations must be versioned.

## 14. Security Model

- Least privilege by default.
- No automatic administrator execution.
- No plaintext credentials.
- Explicit shell execution.
- Executable and arguments separated.
- Tauri capabilities restricted.
- No unrestricted frontend filesystem access.
- Safe path validation.
- Redaction of sensitive output.
- Explicit approval for potentially destructive operations.

## 15. Testing Architecture

Unit tests:
- Domain models.
- State transitions.
- Dependency graph.
- Configuration validation.
- Diagnostic rules.

Integration tests:
- Process startup.
- Process termination.
- Log streaming.
- SSH adapter.
- Health checks.
- Persistence.

Platform tests:
- Windows.
- Linux.
- macOS.

Critical scenarios:
- Missing executable.
- Invalid arguments.
- Port collision.
- Dependency failure.
- Startup timeout.
- Unexpected process exit.
- Process tree cleanup.
- Application shutdown.
- Large log output.
- Invalid configuration.

## 16. Initial Implementation Boundary

MVP modules:
1. Project Manager.
2. Configuration Manager.
3. Process Manager.
4. Service Orchestrator.
5. Log Manager.
6. Basic Health Monitor.
7. SSH Adapter.
8. Basic Diagnostics.
9. SQLite Persistence.

Do not implement a public plugin marketplace, cloud synchronization, AI agents, or advanced Docker management in the initial implementation.

## 17. Definition of Technical Completion

The architecture is considered implemented when:

- Core execution works independently from the UI.
- Service lifecycle is deterministic.
- Dependency ordering is correct.
- Process output is streamed without blocking the UI.
- Process trees are cleaned up safely.
- Configuration is validated before execution.
- Secrets are protected.
- Core abstractions support all three target operating systems.
- Automated tests cover critical execution scenarios.

---

**End of Technical Architecture — DevDeck v0.1.0**
