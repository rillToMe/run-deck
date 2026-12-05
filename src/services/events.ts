import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface EventHandlers<Payload> {
  onChange: (event: Payload) => void;
  onReady: () => void;
  onError: () => void;
}

export function subscribeEvent<Payload>(
  name: string,
  validate: (value: unknown) => value is Payload,
  handlers: EventHandlers<Payload>,
  cleanupError: string,
): () => void {
  let disposed = false;
  let unlisten: UnlistenFn | undefined;
  async function release(listener: UnlistenFn) {
    try {
      await listener();
    } catch {
      if (!disposed) handlers.onError();
      console.error(cleanupError);
    }
  }
  void listen<unknown>(name, ({ payload }) => {
    if (disposed) return;
    if (validate(payload)) handlers.onChange(payload);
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
