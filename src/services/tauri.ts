import { invoke } from "@tauri-apps/api/core";
import type { ProjectRuntimeStatus, RuntimeAction } from "./runtime";
import type { ServiceLogSnapshot } from "./logs";

export type AdapterKind = "native_process" | "ssh_tunnel" | "http_tunnel";

export type EnvironmentValue =
  { type: "literal"; value: string } | { type: "secret_ref"; value: string };

export type HealthProbe =
  | { type: "process_alive" }
  | { type: "tcp"; host: string; port: number }
  | {
      type: "http";
      host: string;
      port: number;
      path: string;
      https: boolean;
      expectedStatus: number;
    };

export interface HealthCheck {
  probe: HealthProbe;
  intervalMs: number;
  timeoutMs: number;
  retries: number;
}

export type ReadinessPolicy =
  "not_checked" | "process_running" | "health_check";

export interface ListenPort {
  host: string;
  port: number;
}

export interface ProjectDraft {
  id: string;
  name: string;
  rootDirectory: string;
  services: ServiceDraft[];
}

export interface ServiceDraft {
  id: string;
  name: string;
  adapter: AdapterKind;
  command: {
    executable: string;
    arguments: string[];
  };
  workingDirectory: string | null;
  environment: Record<string, EnvironmentValue>;
  enabled: boolean;
  dependencies: string[];
  healthCheck?: HealthCheck | null;
  ports?: ListenPort[];
  readinessPolicy?: ReadinessPolicy;
}

export interface ProjectSummary {
  id: string;
  name: string;
  serviceCount: number;
}

export interface ProjectConfiguration {
  schema_version: number;
  project: ProjectDraft;
}

export type ProjectErrorCode =
  | "invalid_project"
  | "project_already_exists"
  | "project_not_found"
  | "persistence_failure"
  | "runtime_busy"
  | "configuration_in_use"
  | "application_closing"
  | "invalid_service_request"
  | "unsupported_adapter"
  | "log_read_failure";

export class ProjectIpcError extends Error {
  constructor(
    readonly code: ProjectErrorCode,
    message: string,
  ) {
    super(message);
    this.name = "ProjectIpcError";
  }
}

interface IpcErrorPayload {
  code: ProjectErrorCode;
  message: string;
}

interface ProjectCommands {
  validate_project: { args: { project: ProjectDraft }; result: ProjectSummary };
  create_project: { args: { project: ProjectDraft }; result: ProjectSummary };
  update_project: { args: { project: ProjectDraft }; result: ProjectSummary };
  list_projects: { args: undefined; result: ProjectSummary[] };
  select_project: { args: { id: string }; result: ProjectConfiguration };
  remove_project: { args: { id: string }; result: void };
}

interface RuntimeCommands {
  get_service_logs: {
    args: { projectId: string; serviceId: string };
    result: ServiceLogSnapshot;
  };
  get_project_runtime: {
    args: { projectId: string };
    result: ProjectRuntimeStatus;
  };
  control_project: {
    args: {
      projectId: string;
      action: RuntimeAction;
      serviceId: string | null;
    };
    result: ProjectRuntimeStatus;
  };
}

function isIpcErrorPayload(error: unknown): error is IpcErrorPayload {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    (error.code === "invalid_project" ||
      error.code === "project_already_exists" ||
      error.code === "project_not_found" ||
      error.code === "persistence_failure" ||
      error.code === "runtime_busy" ||
      error.code === "configuration_in_use" ||
      error.code === "application_closing" ||
      error.code === "invalid_service_request" ||
      error.code === "unsupported_adapter" ||
      error.code === "log_read_failure") &&
    "message" in error &&
    typeof error.message === "string"
  );
}

export async function greet(name: string): Promise<string> {
  return invoke<string>("greet", { name });
}

export async function validateProject(
  project: ProjectDraft,
): Promise<ProjectSummary> {
  return invokeProject("validate_project", { project });
}

async function invokeProject<Command extends keyof ProjectCommands>(
  command: Command,
  args: ProjectCommands[Command]["args"],
): Promise<ProjectCommands[Command]["result"]> {
  try {
    return await invoke<ProjectCommands[Command]["result"]>(command, args);
  } catch (error: unknown) {
    if (isIpcErrorPayload(error)) {
      throw new ProjectIpcError(error.code, error.message);
    }
    throw error;
  }
}

export async function invokeRuntime<Command extends keyof RuntimeCommands>(
  command: Command,
  args: RuntimeCommands[Command]["args"],
): Promise<RuntimeCommands[Command]["result"]> {
  try {
    return await invoke<RuntimeCommands[Command]["result"]>(command, args);
  } catch (error: unknown) {
    if (isIpcErrorPayload(error))
      throw new ProjectIpcError(error.code, error.message);
    throw error;
  }
}

export function createProject(project: ProjectDraft): Promise<ProjectSummary> {
  return invokeProject("create_project", { project });
}

export function updateProject(project: ProjectDraft): Promise<ProjectSummary> {
  return invokeProject("update_project", { project });
}

export function listProjects(): Promise<ProjectSummary[]> {
  return invokeProject("list_projects", undefined);
}

export function selectProject(id: string): Promise<ProjectConfiguration> {
  return invokeProject("select_project", { id });
}

export function removeProject(id: string): Promise<void> {
  return invokeProject("remove_project", { id });
}
