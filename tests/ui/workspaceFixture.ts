import type { Page } from "@playwright/test";
import { emit } from "@tauri-apps/api/event";
import type { ProjectDraft, ProjectErrorCode } from "../../src/services/tauri";

export interface FixtureFailure {
  remaining: number;
  code: ProjectErrorCode;
}

export interface WorkspaceFixtureOptions {
  projects?: ProjectDraft[];
  failures?: Record<string, FixtureFailure>;
  delays?: Record<string, number>;
}

export interface WorkspaceFixtureState {
  projects: ProjectDraft[];
  calls: { command: string; args: Record<string, unknown> }[];
  failures: Record<string, FixtureFailure>;
  delays: Record<string, number>;
  eventCalls: { command: string; args: Record<string, unknown> }[];
  listeners: number[];
}

declare global {
  interface Window {
    workspaceFixture: WorkspaceFixtureState;
    invokeWorkspaceFixture: (
      command: string,
      args?: Record<string, unknown>,
    ) => Promise<unknown>;
    emitProjectChange: (payload: unknown) => Promise<void>;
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
    ({ projects, failures, delays }) => {
      const state: WorkspaceFixtureState = {
        projects: structuredClone(projects),
        calls: [],
        failures: structuredClone(failures),
        delays: structuredClone(delays),
        eventCalls: [],
        listeners: [],
      };
      window.workspaceFixture = state;
      window.invokeWorkspaceFixture = async (command, args = {}) => {
        state.calls.push({ command, args: structuredClone(args) });
        const id = typeof args.id === "string" ? args.id : "";
        const failure =
          state.failures[`${command}:${id}`] ?? state.failures[command];
        if (failure && failure.remaining > 0) {
          failure.remaining -= 1;
          throw { code: failure.code, message: "Synthetic backend failure" };
        }
        const snapshot = structuredClone(state.projects);
        const delay =
          state.delays[`${command}:${id}`] ?? state.delays[command] ?? 0;
        if (delay > 0)
          await new Promise((resolve) => setTimeout(resolve, delay));
        const summary = (project: ProjectDraft) => ({
          id: project.id,
          name: project.name,
          serviceCount: project.services.length,
        });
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
          await window.emitProjectChange({
            version: 1,
            projectId: project.id,
            kind: command === "create_project" ? "created" : "updated",
          });
          return summary(project);
        }
        if (command === "remove_project") {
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
  internals.invoke = async (command, args = {}, options) => {
    if (!command.startsWith("plugin:event|"))
      return invoke(command, args, options);
    state.eventCalls.push({ command, args: structuredClone(args) });
    const failure = state.failures[command];
    if (failure && failure.remaining > 0) {
      failure.remaining -= 1;
      throw new Error("Synthetic event registration failure");
    }
    const result = await invoke(command, args, options);
    if (command === "plugin:event|listen") {
      if (typeof result !== "number")
        throw new Error("Expected a mock listener ID");
      state.listeners.push(result);
      const delay = state.delays[command] ?? 0;
      if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay));
    } else if (command === "plugin:event|unlisten") {
      state.listeners = state.listeners.filter((id) => id !== args.eventId);
    }
    return result;
  };
}
