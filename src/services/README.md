# Frontend IPC

React components call typed wrappers in `tauri.ts`, `runtime.ts`, and `logs.ts`. Each command has an explicit request and response type. Known backend failures become `ProjectIpcError`; UI code maps those codes to recovery messages. Unknown errors remain unknown and must be handled by the caller without displaying raw error details.

Project commands validate, create, update, list, select, or remove registered configurations. Saving never starts a process. Removing a project never deletes its source directory.

## Project changes

After a successful create, update, or removal, Rust emits `devdeck://project-changed`:

```json
{
  "version": 1,
  "projectId": "project-1",
  "kind": "updated"
}
```

`kind` is `created`, `updated`, or `removed`. The event contains no configuration, environment values, or credentials. A notification failure does not turn a committed storage operation into a failed write.

`subscribeProjectChanges` validates incoming notifications and returns an idempotent cleanup function. Cleanup suppresses callbacks immediately and removes the Tauri listener, including when asynchronous registration finishes after cleanup. Registration failures and unsupported payloads reach `onError`; cleanup failures produce a fixed diagnostic message without payload contents.

The workspace reads authoritative data through commands. It loads immediately, then reads again after listener registration to cover changes during setup. Events received during a write are combined into one deferred refresh after the write finishes. A failed subscription keeps manual refresh and CRUD available; the user can reconnect without reloading the app.

Project change events do not represent process health or readiness.

## Service controls

`runtime.ts` exposes `getProjectRuntime(projectId)` and `controlProject(projectId, action, serviceId?)`. The Rust command names are `get_project_runtime` and `control_project`. The control command accepts only a registered project ID, an action, and an optional registered service ID. It never accepts an executable, command string, environment, PID, or path from the control request.

Actions are `start`, `stop`, `restart`, `run_all`, and `stop_all`. Individual actions require a service ID; global actions reject one. Start includes transitive dependencies. Stop includes transitive dependents and preserves dependencies that still have a dependent whose cleanup failed. Restart replaces the selected process; dependents wait for a later manual start. Run All skips disabled services. Stop All can cancel an active startup and waits for its cleanup before stopping remaining processes.

Both commands return a versioned snapshot with project and service state, core-owned action capabilities, current operation, last operation result, PID when active, last exit, and sanitized errors. Readiness remains `not_checked`. The frontend renders state from these snapshots and never treats a submitted request as a successful transition. Revision strings preserve the core's 64-bit sequence without JavaScript number rounding; older responses cannot replace a newer snapshot.

Rust emits `devdeck://runtime-changed` with `{ "version": 1, "revision": "42" }` whenever runtime state changes. The notification carries no process output or configuration. The frontend combines notifications while a status request is pending, fetches the current snapshot, and cleans up its listener on project changes or unmount. Listener failure exposes reconnect and manual refresh.

The application owns one orchestrator for each project it has executed. Reading status does not spawn processes or retain an idle orchestrator. Configuration updates and removals share the runtime registry lock and are rejected until the project has stopped. A stopped configuration change retires the old orchestrator after pending output capture finishes; the next action uses the saved configuration.

Desktop defaults are four concurrent startups, a 30-second startup timeout per service, and a 10-second shutdown timeout per service. Dependency readiness explicitly means process running, which does not imply service ready. Restart policy remains manual by default. Health checks and credential resolution belong to their later implementation tasks.

Closing the application cancels pending startup, stops all managed projects, waits for output capture and supervision, then exits. A cleanup failure keeps the window open and exposes the remaining state for retry. Only processes owned by the existing adapters are stopped. The Windows close integration has been type-checked; interactive Tauri window testing is skipped at the user's request.

## Service logs

`getServiceLogs(projectId, serviceId)` invokes `get_service_logs`. The application checks that the project and service are registered before reading logs through `ProcessLogReader`. Requests contain IDs only; the frontend has no filesystem path or process stdin access. The existing rotating JSONL format is unchanged.

Responses contain version/revision, project/service IDs, chronological entries, a `limited` flag, and a count of skipped invalid entries. Each entry retains its event ID, UTC timestamp, stdout/stderr distinction, sanitized text, and truncation/redaction metadata. Reads scan at most 1 MiB across up to five recent files. Snapshots contain at most 500 entries and 512 KiB of content. Search and copy apply to this loaded window, which can omit earlier retained output.

Successful appends finish writing and flushing before advancing the log revision. The application's existing observer combines log changes on a 500 ms interval and emits `devdeck://logs-changed` with `{ "version": 1, "revision": "42" }`. Notifications contain no log content, paths, or configuration. The frontend reads immediately and after listener setup, combines notifications during an active request, rejects older revisions, and ignores responses after console changes or unmount. Subscription failures expose manual refresh and reconnect. Storage failures preserve the last loaded output with an error message.

Logs are available through the Logs navigation item or View logs in service details. Controls provide stream filtering, case-insensitive literal search, copying visible entries with timestamp/stream labels, auto-scroll, wrapping, and clearing the current view. Auto-scroll pauses when the user scrolls away from the latest output. Clear view hides loaded entries for the current console session and never deletes files. Native text selection supports copying excerpts. Clipboard denial shows a keyboard-copy fallback.

Rendering uses plain React text and the existing storage sanitizer/redactor; it never interprets HTML or executes terminal controls. ANSI color rendering and broader high-volume hardening remain separate checklist work. No new package or configuration migration is required.

## Verification

`npm run test:ui` runs browser tests with Tauri's official IPC mock. Event tests exercise the real frontend service, asynchronous registration, Strict Mode cleanup, invalid payloads, reconnect, and changes during writes. Control tests cover authoritative states, busy requests, partial errors, Stop All during startup, stale responses, and small windows. Log tests cover on-demand loading, stream/search filters, clipboard success/denial, clearing without deleting, auto-scroll pause/resume, stale console responses, errors/reconnect, notification bursts, wrapping, and both themes at 1280/800/360px.

`cargo test --lib` from `src-tauri` includes command tests using Tauri's mock runtime, a real migrated SQLite database, and native child processes. Runtime tests also cover request cancellation, concurrent actions, shutdown retry, unsupported adapters, and output persistence before shutdown. Log tests exercise rotated-file ordering, entry/byte limits, corrupt and oversized files, service isolation, safe storage errors, and native output reaching both storage and the notification bridge. These tests do not open a desktop window.
