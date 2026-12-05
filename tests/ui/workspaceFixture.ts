import type { Page } from "@playwright/test";
import { emit } from "@tauri-apps/api/event";
import type { ProjectDraft, ProjectErrorCode } from "../../src/services/tauri";
import type { ProjectRuntimeStatus } from "../../src/services/runtime";
import type { ServiceLogSnapshot } from "../../src/services/logs";

export interface FixtureFailure {
  remaining: number;
  code: ProjectErrorCode;
}

export interface WorkspaceFixtureOptions {
  projects?: ProjectDraft[];
  failures?: Record<string, FixtureFailure>;
  delays?: Record<string, number>;
  logs?: Record<string, ServiceLogSnapshot>;
}

export interface WorkspaceFixtureState {
  projects: ProjectDraft[];
  calls: { command: string; args: Record<string, unknown> }[];
  failures: Record<string, FixtureFailure>;
  delays: Record<string, number>;
  eventCalls: { command: string; args: Record<string, unknown> }[];
  listeners: number[];
  runtimeListeners: number[];
  runtimes: Record<string, ProjectRuntimeStatus>;
  logs: Record<string, ServiceLogSnapshot>;
  logListeners: number[];
}

declare global {
  interface Window {
    workspaceFixture: WorkspaceFixtureState;
    invokeWorkspaceFixture: (
      command: string,
      args?: Record<string, unknown>,
    ) => Promise<unknown>;
    emitProjectChange: (payload: unknown) => Promise<void>;
    emitRuntimeChange: (revision: string) => Promise<void>;
    emitLogChange: (payload: unknown) => Promise<void>;
  }
}

export const fixtureProjects: ProjectDraft[] = [
  {
    id: "atlas",
    name: "Atlas workspace",
    rootDirectory: "/workspaces/atlas",
    services: [
      {
        id: "database",
        name: "Database",
        adapter: "native_process",
        command: {
          executable: "database",
          arguments: ["--directory", "/data/atlas workspace"],
        },
        workingDirectory: "/workspaces/atlas/database",
        environment: { PORT: { type: "literal", value: "5432" } },
        enabled: true,
        dependencies: [],
      },
      {
        id: "api",
        name: "API server",
        adapter: "native_process",
        command: {
          executable: "node",
          arguments: [
            "server.js",
            "--label",
            "a value with spaces",
            "",
            "literal;echo nothing",
          ],
        },
        workingDirectory: "/workspaces/atlas/api",
        environment: {
          NODE_ENV: { type: "literal", value: "development" },
          API_TOKEN: { type: "secret_ref", value: "vault/atlas-api" },
        },
        enabled: true,
        dependencies: ["database"],
      },
      {
        id: "worker",
        name: "Background worker",
        adapter: "native_process",
        command: { executable: "worker", arguments: [] },
        workingDirectory: null,
        environment: {},
        enabled: false,
        dependencies: [],
      },
    ],
  },
  {
    id: "beacon",
    name: "Beacon workspace",
    rootDirectory: "/workspaces/beacon",
    services: [],
  },
];

export async function installWorkspaceFixture(
  page: Page,
  options: WorkspaceFixtureOptions = {},
) {
  await page.addInitScript(
    ({ projects, failures, delays, logs }) => {
      const state: WorkspaceFixtureState = {
        projects: structuredClone(projects),
        calls: [],
        failures: structuredClone(failures),
        delays: structuredClone(delays),
        eventCalls: [],
        listeners: [],
        runtimeListeners: [],
        runtimes: {},
        logs: structuredClone(logs),
        logListeners: [],
      };
      window.workspaceFixture = state;
      window.invokeWorkspaceFixture = async (command, args = {}) => {
        state.calls.push({ command, args: structuredClone(args) });
        const id =
          typeof args.id === "string"
            ? args.id
            : typeof args.projectId === "string"
              ? args.projectId
              : "";
        const serviceId =
          typeof args.serviceId === "string" ? args.serviceId : "";
        const failure =
          state.failures[`${command}:${id}:${serviceId}`] ??
          state.failures[`${command}:${id}`] ??
          state.failures[command];
        if (failure && failure.remaining > 0) {
          failure.remaining -= 1;
          throw { code: failure.code, message: "Synthetic backend failure" };
        }
        const snapshot = structuredClone(state.projects);
        function runtimeStatus(): ProjectRuntimeStatus {
          if (state.runtimes[id]) return state.runtimes[id];
          const project = state.projects.find((project) => project.id === id);
          if (!project)
            throw {
              code: "project_not_found",
              message: "Synthetic missing project",
            };
          const runtime: ProjectRuntimeStatus = {
            version: 1,
            revision: "0",
            projectId: id,
            operation: null,
            lastResult: null,
            canRunAll: project.services.some((service) => service.enabled),
            canStopAll: false,
            canEditConfiguration: true,
            closing: false,
            shutdownFailed: false,
            executionUnavailable: null,
            services: project.services.map((service) => ({
              serviceId: service.id,
              state: "stopped",
              readiness:
                !service.readinessPolicy ||
                service.readinessPolicy === "not_checked"
                  ? "not_checked"
                  : "not_ready",
              portConflict: null,
              health: {
                state: "unknown",
                checkedAtUnixMs: null,
                consecutiveFailures: 0,
                issue: null,
              },
              processId: null,
              lastExit: null,
              lastError: null,
              canStart: service.enabled,
              canStop: false,
              canRestart: false,
            })),
          };
          state.runtimes[id] = runtime;
          return runtime;
        }
        const runtimeSnapshot =
          command === "get_project_runtime"
            ? structuredClone(runtimeStatus())
            : null;
        const logSnapshot =
          command === "get_service_logs"
            ? structuredClone(
                state.logs[`${id}/${serviceId}`] ??
                  ({
                    version: 1,
                    revision: "0",
                    projectId: id,
                    serviceId,
                    entries: [],
                    limited: false,
                    skippedEntries: 0,
                  } satisfies ServiceLogSnapshot),
              )
            : null;
        const delay =
          state.delays[`${command}:${id}:${serviceId}`] ??
          state.delays[`${command}:${id}`] ??
          state.delays[command] ??
          0;
        if (delay > 0)
          await new Promise((resolve) => setTimeout(resolve, delay));
        const summary = (project: ProjectDraft) => ({
          id: project.id,
          name: project.name,
          serviceCount: project.services.length,
        });
        if (command === "get_project_runtime") return runtimeSnapshot;
        if (command === "get_service_logs") return logSnapshot;
        if (command === "control_project")
          return structuredClone(runtimeStatus());
        if (command === "list_projects") return snapshot.map(summary);
        if (command === "select_project") {
          const project = snapshot.find((item) => item.id === id);
          if (!project)
            throw {
              code: "project_not_found",
              message: "Synthetic missing project",
            };
          return { schema_version: 1, project };
        }
        if (command === "create_project" || command === "update_project") {
          const project = structuredClone(args.project) as ProjectDraft;
          const exists = state.projects.some((item) => item.id === project.id);
          if (
            command === "update_project" &&
            state.runtimes[project.id]?.canEditConfiguration === false
          )
            throw {
              code: "configuration_in_use",
              message: "Synthetic configuration guard",
            };
          if (command === "create_project" && exists)
            throw {
              code: "project_already_exists",
              message: "Synthetic duplicate",
            };
          if (command === "update_project" && !exists)
            throw {
              code: "project_not_found",
              message: "Synthetic missing project",
            };
          state.projects = exists
            ? state.projects.map((item) =>
                item.id === project.id ? project : item,
              )
            : [...state.projects, project];
          delete state.runtimes[project.id];
          await window.emitProjectChange({
            version: 1,
            projectId: project.id,
            kind: command === "create_project" ? "created" : "updated",
          });
          return summary(project);
        }
        if (command === "remove_project") {
          if (state.runtimes[id]?.canEditConfiguration === false)
            throw {
              code: "configuration_in_use",
              message: "Synthetic configuration guard",
            };
          state.projects = state.projects.filter(
            (project) => project.id !== id,
          );
          await window.emitProjectChange({
            version: 1,
            projectId: id,
            kind: "removed",
          });
          return;
        }
        throw new Error(`Unexpected fixture command: ${command}`);
      };
    },
    {
      projects: options.projects ?? fixtureProjects,
      failures: options.failures ?? {},
      delays: options.delays ?? {},
      logs: options.logs ?? {},
    },
  );
  await page.route("**/src/main.tsx*", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: `import { mockIPC } from "/node_modules/@tauri-apps/api/mocks.js";
import { recordWorkspaceEvents } from "/tests/ui/workspaceFixture.ts";
mockIPC(window.invokeWorkspaceFixture, { shouldMockEvents: true });
recordWorkspaceEvents();
${await response.text()}`,
    });
  });
}

export function recordWorkspaceEvents() {
  const internals = (
    window as Window & {
      __TAURI_INTERNALS__: {
        invoke: (
          command: string,
          args?: Record<string, unknown>,
          options?: unknown,
        ) => Promise<unknown>;
      };
    }
  ).__TAURI_INTERNALS__;
  const invoke = internals.invoke;
  const state = window.workspaceFixture;
  window.emitProjectChange = (payload) =>
    emit("devdeck://project-changed", payload);
  window.emitRuntimeChange = (revision) =>
    emit("devdeck://runtime-changed", { version: 1, revision });
  window.emitLogChange = (payload) => emit("devdeck://logs-changed", payload);
  internals.invoke = async (command, args = {}, options) => {
    if (!command.startsWith("plugin:event|"))
      return invoke(command, args, options);
    state.eventCalls.push({ command, args: structuredClone(args) });
    const failure =
      state.failures[`${command}:${String(args.event)}`] ??
      state.failures[command];
    if (failure && failure.remaining > 0) {
      failure.remaining -= 1;
      throw new Error("Synthetic event registration failure");
    }
    const result = await invoke(command, args, options);
    if (command === "plugin:event|listen") {
      if (typeof result !== "number")
        throw new Error("Expected a mock listener ID");
      if (args.event === "devdeck://runtime-changed")
        state.runtimeListeners.push(result);
      else if (args.event === "devdeck://logs-changed")
        state.logListeners.push(result);
      else state.listeners.push(result);
      const delay = state.delays[command] ?? 0;
      if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay));
    } else if (command === "plugin:event|unlisten") {
      state.listeners = state.listeners.filter((id) => id !== args.eventId);
      state.runtimeListeners = state.runtimeListeners.filter(
        (id) => id !== args.eventId,
      );
      state.logListeners = state.logListeners.filter(
        (id) => id !== args.eventId,
      );
    }
    return result;
  };
}
