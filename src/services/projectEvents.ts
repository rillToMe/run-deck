import { subscribeEvent, type EventHandlers } from "./events";

export const PROJECT_CHANGED_EVENT = "devdeck://project-changed";

export interface ProjectChangeEvent {
  version: 1;
  projectId: string;
  kind: "created" | "updated" | "removed";
}

function isProjectChangeEvent(value: unknown): value is ProjectChangeEvent {
  return (
    typeof value === "object" &&
    value !== null &&
    "version" in value &&
    value.version === 1 &&
    "projectId" in value &&
    typeof value.projectId === "string" &&
    value.projectId.trim().length > 0 &&
    "kind" in value &&
    (value.kind === "created" ||
      value.kind === "updated" ||
      value.kind === "removed")
  );
}

export function subscribeProjectChanges(
  handlers: EventHandlers<ProjectChangeEvent>,
): () => void {
  return subscribeEvent(
    PROJECT_CHANGED_EVENT,
    isProjectChangeEvent,
    handlers,
    "Could not remove the project update listener.",
  );
}
