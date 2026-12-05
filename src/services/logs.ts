import { invokeRuntime } from "./tauri";
import { subscribeEvent, type EventHandlers } from "./events";

export interface LogEntry {
  eventId: string;
  projectId: string;
  serviceId: string;
  timestampUnixMs: number;
  stream: "stdout" | "stderr";
  content: string;
  ansiSequencesRemoved: boolean;
  originalByteLength: number;
  storedByteLength: number;
  redacted: boolean;
  truncated: boolean;
}

export interface ServiceLogSnapshot {
  version: 1;
  revision: string;
  projectId: string;
  serviceId: string;
  entries: LogEntry[];
  limited: boolean;
  skippedEntries: number;
}

interface LogChangeEvent {
  version: 1;
  revision: string;
}

export function getServiceLogs(
  projectId: string,
  serviceId: string,
): Promise<ServiceLogSnapshot> {
  return invokeRuntime("get_service_logs", { projectId, serviceId });
}

export function subscribeLogChanges(
  handlers: EventHandlers<LogChangeEvent>,
): () => void {
  return subscribeEvent(
    "devdeck://logs-changed",
    (value): value is LogChangeEvent =>
      typeof value === "object" &&
      value !== null &&
      "version" in value &&
      value.version === 1 &&
      "revision" in value &&
      typeof value.revision === "string" &&
      /^\d+$/.test(value.revision),
    handlers,
    "Could not remove the log update listener.",
  );
}

export async function copyLogText(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}
