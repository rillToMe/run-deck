# Frontend IPC

React components call typed wrappers in `tauri.ts`. Each project command has an explicit request and response type. Known backend failures become `ProjectIpcError`; UI code maps those codes to recovery messages. Unknown errors remain unknown and must be handled by the caller without displaying raw error details.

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

Runtime lifecycle commands, process state events, and log streams belong to the subsequent controls and log-viewer work. Project change events do not represent process health or readiness.

## Verification

`npm run test:ui` runs browser tests with Tauri's official IPC mock. Event tests exercise the real frontend service, asynchronous registration, Strict Mode cleanup, invalid payloads, reconnect, and changes during writes.

`cargo test --lib` from `src-tauri` includes command tests using Tauri's mock runtime and a real migrated SQLite database. These tests do not open a desktop window.
