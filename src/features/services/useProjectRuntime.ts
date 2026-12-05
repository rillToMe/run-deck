import { useEffect, useRef, useState } from "react";
import type { ProjectDraft } from "../../services/tauri";
import {
  controlProject,
  getProjectRuntime,
  subscribeRuntimeChanges,
  type ProjectRuntimeStatus,
  type RuntimeAction,
} from "../../services/runtime";
import { projectErrorMessage } from "../projects/projectErrors";

interface RuntimeContext {
  disposed: boolean;
  snapshot: ProjectRuntimeStatus | null;
  pending: Set<RuntimeAction>;
  refresh: () => void;
  apply: (value: ProjectRuntimeStatus) => void;
}

export function useProjectRuntime(project: ProjectDraft | null) {
  const [snapshot, setSnapshot] = useState<ProjectRuntimeStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [operationError, setOperationError] = useState<string | null>(null);
  const [eventError, setEventError] = useState(false);
  const [pending, setPending] = useState<RuntimeAction[]>([]);
  const [subscriptionRevision, setSubscriptionRevision] = useState(0);
  const context = useRef<RuntimeContext | null>(null);

  useEffect(() => {
    setSnapshot(null);
    setError(null);
    setOperationError(null);
    setEventError(false);
    setPending([]);
    if (!project) {
      context.current = null;
      return;
    }
    let loading = false;
    let queued = false;
    const current: RuntimeContext = {
      disposed: false,
      snapshot: null,
      pending: new Set(),
      apply(value) {
        if (
          current.disposed ||
          value.projectId !== project.id ||
          value.version !== 1
        )
          return;
        if (
          current.snapshot &&
          BigInt(value.revision) < BigInt(current.snapshot.revision)
        )
          return;
        current.snapshot = value;
        setSnapshot(value);
        setError(null);
      },
      refresh() {
        if (current.disposed) return;
        if (loading) {
          queued = true;
          return;
        }
        loading = true;
        void getProjectRuntime(project.id)
          .then(current.apply)
          .catch((failure: unknown) => {
            if (!current.disposed) {
              setError(projectErrorMessage(failure));
              setSnapshot(null);
              current.snapshot = null;
            }
          })
          .finally(() => {
            loading = false;
            if (queued && !current.disposed) {
              queued = false;
              current.refresh();
            }
          });
      },
    };
    context.current = current;
    const stop = subscribeRuntimeChanges({
      onReady: () => {
        setEventError(false);
        current.refresh();
      },
      onChange: () => {
        setEventError(false);
        current.refresh();
      },
      onError: () => {
        setEventError(true);
      },
    });
    current.refresh();
    return () => {
      current.disposed = true;
      stop();
    };
  }, [project, subscriptionRevision]);

  async function execute(action: RuntimeAction, serviceId?: string) {
    const current = context.current;
    if (!project || !current || current.disposed || current.pending.has(action))
      return;
    if (current.pending.size > 0 && action !== "stop_all") return;
    current.pending.add(action);
    setPending([...current.pending]);
    setOperationError(null);
    try {
      current.apply(await controlProject(project.id, action, serviceId));
    } catch (failure: unknown) {
      if (!current.disposed) setOperationError(projectErrorMessage(failure));
    } finally {
      current.pending.delete(action);
      if (!current.disposed) {
        setPending([...current.pending]);
        current.refresh();
      }
    }
  }

  return {
    snapshot: snapshot?.projectId === project?.id ? snapshot : null,
    error: operationError ?? error,
    eventError,
    pending,
    execute,
    refresh: () => {
      setOperationError(null);
      context.current?.refresh();
    },
    reconnect: () => setSubscriptionRevision((value) => value + 1),
  };
}

export type ProjectRuntime = ReturnType<typeof useProjectRuntime>;
