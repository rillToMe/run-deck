import { invokeRuntime, type ListenPort } from "./tauri";
import { subscribeEvent, type EventHandlers } from "./events";

export type ProcessState =
  "stopped" | "starting" | "running" | "stopping" | "failed";
export type RuntimeAction =
  "start" | "stop" | "restart" | "run_all" | "stop_all";

export type ReadinessState = "not_checked" | "waiting" | "ready" | "not_ready";

export interface HealthSnapshot {
  state: "unknown" | "healthy" | "degraded" | "unhealthy";
  checkedAtUnixMs: number | null;
  consecutiveFailures: number;
  issue:
    | "timeout"
    | "connection_failed"
    | "unexpected_http_status"
    | "check_failed"
    | null;
}

export interface RuntimeIssue {
  serviceId: string | null;
  code: string;
  message: string;
}
export interface RuntimeOperation {
  action: RuntimeAction;
  serviceId: string | null;
}
export interface RuntimeResult {
  action: RuntimeAction;
  outcome: "succeeded" | "partial" | "failed" | "cancelled";
  issues: RuntimeIssue[];
}
export interface ServiceRuntimeStatus {
  serviceId: string;
  state: ProcessState;
  readiness: ReadinessState;
  portConflict: ListenPort | null;
  health: HealthSnapshot;
  processId: number | null;
  lastExit: { code: number | null; success: boolean } | null;
  lastError: RuntimeIssue | null;
  canStart: boolean;
  canStop: boolean;
  canRestart: boolean;
}
export interface ProjectRuntimeStatus {
  version: 1;
  revision: string;
  projectId: string;
  operation: RuntimeOperation | null;
  lastResult: RuntimeResult | null;
  services: ServiceRuntimeStatus[];
  canRunAll: boolean;
  canStopAll: boolean;
  canEditConfiguration: boolean;
  closing: boolean;
  shutdownFailed: boolean;
  executionUnavailable: string | null;
}

interface RuntimeChangeEvent {
  version: 1;
  revision: string;
}
function isRuntimeChange(value: unknown): value is RuntimeChangeEvent {
  return (
    typeof value === "object" &&
    value !== null &&
    "version" in value &&
    value.version === 1 &&
    "revision" in value &&
    typeof value.revision === "string" &&
    /^\d+$/.test(value.revision)
  );
}

export function subscribeRuntimeChanges(
  handlers: EventHandlers<RuntimeChangeEvent>,
): () => void {
  return subscribeEvent(
    "devdeck://runtime-changed",
    isRuntimeChange,
    handlers,
    "Could not remove the runtime update listener.",
  );
}

export function getProjectRuntime(
  projectId: string,
): Promise<ProjectRuntimeStatus> {
  return invokeRuntime("get_project_runtime", { projectId });
}
export function controlProject(
  projectId: string,
  action: RuntimeAction,
  serviceId?: string,
): Promise<ProjectRuntimeStatus> {
  return invokeRuntime("control_project", {
    projectId,
    action,
    serviceId: serviceId ?? null,
  });
}
