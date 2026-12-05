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

Both commands return a versioned snapshot with project and service state, readiness, core-owned action capabilities, current operation, last operation result, PID when active, last exit, and sanitized errors. The frontend renders state from these snapshots and never treats a submitted request as a successful transition. Revision strings preserve the core's 64-bit sequence without JavaScript number rounding; older responses cannot replace a newer snapshot.

Rust emits `devdeck://runtime-changed` with `{ "version": 1, "revision": "42" }` whenever runtime state changes. The notification carries no process output or configuration. The frontend combines notifications while a status request is pending, fetches the current snapshot, and cleans up its listener on project changes or unmount. Listener failure exposes reconnect and manual refresh.

The application owns one orchestrator for each project it has executed. Reading status does not spawn processes or retain an idle orchestrator. Configuration updates and removals share the runtime registry lock and are rejected until the project has stopped. A stopped configuration change retires the old orchestrator after pending output capture finishes; the next action uses the saved configuration.

Desktop defaults are four concurrent startups, a 30-second startup timeout per service, and a 10-second shutdown timeout per service. Dependencies use each service's configured readiness policy. Legacy configurations retain process-based ordering without claiming readiness. Restart policy remains manual by default. Credential resolution belongs to its later implementation task.

Closing the application cancels pending startup, stops all managed projects, waits for output capture and supervision, then exits. A cleanup failure keeps the window open and exposes the remaining state for retry. Only processes owned by the existing adapters are stopped. The Windows close integration has been type-checked; interactive Tauri window testing is skipped at the user's request.

## Health monitoring

Services accept an optional `healthCheck`. Existing configurations without this field keep monitoring disabled and retain schema version 1. The service form supports None, Process alive, TCP connection, and HTTP endpoint, including HTTPS. Editing a service preserves its configured check; selecting None removes it. Saving configuration does not run a check or start a process.

```json
{
  "healthCheck": {
    "probe": {
      "type": "http",
      "host": "127.0.0.1",
      "port": 8080,
      "path": "/health",
      "https": false,
      "expectedStatus": 200
    },
    "intervalMs": 5000,
    "timeoutMs": 1000,
    "retries": 2
  }
}
```

Other probe shapes are `{ "type": "process_alive" }` and `{ "type": "tcp", "host": "127.0.0.1", "port": 8080 }`. Core validation rejects unknown fields, invalid hosts, zero ports, paths with queries or fragments, and invalid limits. Interval is 100–3,600,000 ms, timeout is 10–60,000 ms, and retries are 0–10. Expected HTTP status is an exact match from 200–599. Hosts accept DNS names or IPv4/IPv6 addresses without a scheme, credentials, brackets, or path.

The native adapter checks its owned process, opens a TCP connection, or sends an HTTP GET. HTTP checks inspect status without reading the response body and disable redirects and proxies. HTTPS uses reqwest with rustls and certificate verification enabled. Check requests do not accept custom headers or credentials. Runtime errors expose fixed issue codes rather than endpoint, response, or internal error text.

The lifecycle starts monitoring when a configured service runs, limits the application to eight concurrent probes, and waits the configured interval after each completed check. Failed checks within the retry allowance produce `degraded`; the next consecutive failure produces `unhealthy`. A successful check restores `healthy` and clears the failure count. Checks continue after failures and do not stop or restart the process. Stop, exit, and restart cancel the active probe; generation checks reject stale results.

Each service runtime snapshot includes `health` with `state`, `checkedAtUnixMs`, `consecutiveFailures`, and `issue`. State is `unknown`, `healthy`, `degraded`, or `unhealthy`. Issue is null or `timeout`, `connection_failed`, `unexpected_http_status`, or `check_failed`. Health changes use the existing revision notifications. Stopped and unconfigured services have an unknown snapshot without a timestamp. The detail panel renders health, target, limits, timestamp, and a fixed failure description. Process state, health, and readiness remain separate core-owned values.

## Startup ports and readiness

The service form's Startup checks section declares optional local TCP addresses and an explicit readiness policy:

```json
{
  "ports": [{ "host": "127.0.0.1", "port": 8080 }],
  "readinessPolicy": "health_check"
}
```

Port declarations describe addresses the configured command will bind; they do not change command arguments, environment, or network exposure. Declarations require IPv4/IPv6 literals, ports 1–65535, no overlapping entries, and at most 32 entries per service. IPv4-mapped IPv6 addresses compare as IPv4. Wildcards are treated conservatively as overlapping matching addresses; an IPv6 wildcard also covers IPv4. Health targets remain separate because a check may connect to another service or remote endpoint. An undeclared port and UDP ports are outside this preflight.

Before native spawn, the adapter checks declared addresses with sockets that have address reuse disabled. Windows additionally checks bounded IPv4/IPv6 listener tables and requests exclusive binding to detect wildcard listeners reliably. Probe sockets never listen for incoming requests. The application retains address claims across preparation and the managed process lifetime, so concurrent services and projects cannot claim overlapping ports. Preparation failure, discarded preparation, confirmed stop, and natural exit release claims. Socket2 was already transitive and is now a direct dependency for socket options; the lockfile adds only the application dependency edge.

Probe sockets close immediately before spawn so the child can bind. An unrelated process can acquire a port during this unavoidable handoff; the child's actual bind and configured health check remain authoritative. A conflict returns the safe `port_conflict` code and a nullable `portConflict` object containing only the configured address. The UI displays the address without process owner information or raw OS error text. DevDeck never stops the existing listener or changes its configuration. Retry requires a user action after the conflict is resolved.

Readiness policies are `not_checked`, `process_running`, and `health_check`. The default `not_checked` preserves old configurations and schema version 1: process-based dependency ordering continues, while readiness stays explicitly unchecked. `process_running` marks a running process Ready only because the user selected that policy. `health_check` requires a configured health check and waits for a successful result before completing startup and scheduling dependents. Its state is Waiting before the first result, Ready on Healthy, and Not ready on Degraded/Unhealthy, timeout, stop, or exit.

Readiness uses the remaining startup deadline, including time spent preparing and spawning. Cancellation interrupts the wait; Stop All can cancel startup and stop its managed processes. A readiness timeout returns `readiness_timeout` while retaining the running process, its monitor, and cleanup controls. Health monitoring continues and a later success clears the timeout error. Dependent services remain blocked until a manual retry. Restart waits for the new process generation's readiness. A dependency's current readiness is checked again before and after a dependent starts. Later health degradation updates readiness but does not automatically stop already-running dependents.

Snapshots serialize readiness as `not_checked`, `waiting`, `ready`, or `not_ready`. The service list and detail panel render these authoritative states with labels and icons. Editing preserves declared ports and policy; selecting Not checked or removing all ports omits the optional fields on save. Removing the health check while using health-check readiness requires selecting another policy.

## Service logs

`getServiceLogs(projectId, serviceId)` invokes `get_service_logs`. The application checks that the project and service are registered before reading logs through `ProcessLogReader`. Requests contain IDs only; the frontend has no filesystem path or process stdin access. Rotating JSONL records remain compatible with existing files. An optional `ansiStyles` array stores typed text-style ranges using UTF-16 offsets; old records default to no styles.

Responses contain version/revision, project/service IDs, chronological entries, a `limited` flag, and a count of skipped invalid entries. Each entry retains its event ID, UTC timestamp, stdout/stderr distinction, sanitized text, and truncation/redaction metadata. Reads scan at most 1 MiB across up to five recent files. Snapshots contain at most 500 entries and 512 KiB of content. Displayed entries are limited to 16 KiB and 256 newline characters, with a truncation label when clipped. Search and copy apply to this loaded window, which can omit earlier retained output.

Successful appends finish writing and flushing before advancing the log revision. The application's existing observer combines log changes on a 500 ms interval and emits `devdeck://logs-changed` with `{ "version": 1, "revision": "42" }`. Notifications contain no log content, paths, or configuration. The frontend reads immediately and after listener setup, combines notifications during an active request, rejects older revisions, and ignores responses after console changes or unmount. Subscription failures expose manual refresh and reconnect. Storage failures preserve the last loaded output with an error message.

Logs are available through the Logs navigation item or View logs in service details. Controls provide stream filtering, case-insensitive literal search, copying visible entries with timestamp/stream labels, auto-scroll, wrapping, and clearing the current view. Auto-scroll pauses when the user scrolls away from the latest output or selects text. Clear view hides loaded entries for the current console session and never deletes files. Native text selection supports copying excerpts. Clipboard denial shows a keyboard-copy fallback.

The lifecycle owns one `ProcessOutputCapture` per process generation. Its independent stdout/stderr normalizers preserve partial UTF-8, escape parsing, style, and redaction state between reads. Complete lines are persisted after LF or CR; CRLF produces one newline. An unterminated line stays buffered until EOF. Shutdown waits for that final persistence. Line buffers stop at 64 KiB; oversized lines become an omission notice. Native queue loss generates a safe loss notice and discards incomplete lines before resuming at a newline.

The ANSI allowlist supports 16 foreground colors, bold, and underline. Colors map to readable theme values rather than trusting arbitrary output colors. Backgrounds, inverse/conceal/blink, hyperlinks, clipboard operations, cursor movement, and terminal commands are ignored. The parser removes OSC/DCS/APC/PM/SOS and dangerous C0/C1 controls across chunk boundaries. Bidi formatting controls are removed while RTL/CJK text, emoji, and ZWNJ remain intact. Incomplete escape strings remain suppressed until termination or EOF. Each entry has at most 128 style ranges; a snapshot has at most 1,024. Invalid ranges fall back to plain text.

Redaction runs before persistence for recognized sensitive fields, Bearer values, known sensitive literals, escaped/multiline quoted values, and private-key blocks. Redacted entries lose their styles to avoid stale offsets. The reader also rechecks saved content; when a recognized sensitive pattern crosses legacy entry boundaries, it withholds the loaded stream window. Existing files are not rewritten, and earlier credentials already saved by older versions are outside this read-time repair.

The frontend validates response shape, byte/line/count limits, IDs, duplicate events, control characters, and style ranges before rendering. It creates text nodes and fixed style attributes only; output never supplies HTML, URLs, class names, or CSS. Copy always produces plain text. Unchanged entries retain object identity and memoized rows so live updates preserve selected text and keyboard focus.

Within the viewer, Ctrl/Cmd+F focuses search; Escape clears search and returns to output. Arrow/Page/Home/End scroll output; Ctrl/Cmd+End resumes following. Tab leaves the console normally. Refresh keeps focus while guarded with `aria-disabled`. Service switching preserves active controls; removing the console returns focus to the workspace heading. Short windows use compact filters and a scrollable console of at least 160px. No new dependency or configuration migration is required.

## Verification

`npm run test:ui` runs browser tests with Tauri's official IPC mock. Event tests exercise the real frontend service, asynchronous registration, Strict Mode cleanup, invalid payloads, reconnect, and changes during writes. Control tests cover authoritative states, busy requests, partial errors, Stop All during startup, stale responses, and small windows. Health tests cover all probe forms, preservation and removal during edits, invalid targets and limits, authoritative status updates, keyboard focus, and both themes at 1280/800/360px. Log tests cover on-demand loading, stream/search filters, clipboard success/denial, clearing without deleting, auto-scroll pause/resume, stale console responses, errors/reconnect, notification bursts, wrapping, ANSI styles and contrast, malformed payloads, keyboard/focus, selection preservation, a changing 500-entry window, and both themes at 1280/800/360px.

`cargo test --lib` from `src-tauri` includes command tests using Tauri's mock runtime, a real migrated SQLite database, and native child processes. Runtime tests also cover request cancellation, concurrent actions, shutdown retry, unsupported adapters, and output persistence before shutdown. Log tests exercise rotated-file ordering, entry/byte limits, corrupt and oversized files, service isolation, safe storage errors, native notifications, every UTF-8/SGR chunk boundary, malicious terminal controls, credential/private-key redaction, stream/process separation, EOF flushing, lost bytes, legacy records, and 4 MiB of real native output. These tests do not open a desktop window.

Health tests also use local TCP/HTTP servers and owned native processes to check success, connection refusal, unexpected status, redirect refusal, header timeout, cancellation of an open connection, retry thresholds, recovery, exit and restart cleanup, safe IPC errors, and YAML/SQLite round trips. Startup tests cover busy IPv4/IPv6/wildcard listeners, bounded Windows table parsing, claim cleanup, delayed native binding, readiness dependency ordering, timeout and late recovery, cancellation/abort, automatic restart, safe errors, and persistence. Browser startup tests cover policy/port editing, validation, failed-save retry, authoritative status/error rendering, focus, and both themes at three window sizes.

The current verification ran on Windows: 184 Rust tests passed with one ignored child-process helper, and all 121 browser tests passed across three groups. Frontend build, native Rust build, Clippy with warnings denied, formatting, and diff checks passed. Linux, macOS, interactive Tauri health/startup testing, and a live HTTPS endpoint were not tested.
