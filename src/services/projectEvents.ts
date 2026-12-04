import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export const PROJECT_CHANGED_EVENT = "devdeck://project-changed";

export interface ProjectChangeEvent {
  version: 1;
  projectId: string;
  kind: "created" | "updated" | "removed";
}

interface ProjectChangeHandlers {
  onChange: (event: ProjectChangeEvent) => void;
  onReady: () => void;
  onError: () => void;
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
  handlers: ProjectChangeHandlers,
): () => void {
  let disposed = false;
  let unlisten: UnlistenFn | undefined;

  async function release(listener: UnlistenFn) {
    try {
      await listener();
    } catch {
      if (!disposed) handlers.onError();
      console.error("Could not remove the project update listener.");
    }
  }

  void listen<unknown>(PROJECT_CHANGED_EVENT, ({ payload }) => {
    if (disposed) return;
    if (isProjectChangeEvent(payload)) handlers.onChange(payload);
    else handlers.onError();
  })
    .then((listener) => {
      if (disposed) {
        void release(listener);
        return;
      }
      unlisten = listener;
      handlers.onReady();
    })
    .catch(() => {
      if (!disposed) handlers.onError();
    });

  return () => {
    if (disposed) return;
    disposed = true;
    if (unlisten) {
      void release(unlisten);
      unlisten = undefined;
    }
  };
}
