import { useEffect, useRef, useState } from "react";
import {
  getServiceLogs,
  sameLogEntry,
  subscribeLogChanges,
  type ServiceLogSnapshot,
} from "../../services/logs";
import { projectErrorMessage } from "../projects/projectErrors";

export function useServiceLogs(projectId: string, serviceId: string) {
  const [snapshot, setSnapshot] = useState<ServiceLogSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [eventError, setEventError] = useState(false);
  const [loading, setLoading] = useState(true);
  const [subscriptionRevision, setSubscriptionRevision] = useState(0);
  const refresh = useRef<() => void>(() => {});

  useEffect(() => {
    let disposed = false;
    let pending = false;
    let queued = false;
    let current: ServiceLogSnapshot | null = null;
    setSnapshot(null);
    setError(null);
    setEventError(false);
    setLoading(true);
    function load() {
      if (disposed) return;
      if (pending) {
        queued = true;
        return;
      }
      pending = true;
      setLoading(true);
      void getServiceLogs(projectId, serviceId)
        .then((value) => {
          if (disposed) return;
          if (
            value.version !== 1 ||
            value.projectId !== projectId ||
            value.serviceId !== serviceId ||
            !/^\d+$/.test(value.revision)
          ) {
            throw new Error("Invalid log response");
          }
          if (!current || BigInt(value.revision) >= BigInt(current.revision)) {
            const previous = new Map(
              current?.entries.map((entry) => [entry.eventId, entry]),
            );
            value.entries = value.entries.map((entry) => {
              const existing = previous.get(entry.eventId);
              return existing && sameLogEntry(existing, entry)
                ? existing
                : entry;
            });
            current = value;
            setSnapshot(value);
            setError(null);
          }
        })
        .catch((failure: unknown) => {
          if (!disposed) setError(projectErrorMessage(failure));
        })
        .finally(() => {
          pending = false;
          if (!disposed) {
            setLoading(false);
            if (queued) {
              queued = false;
              load();
            }
          }
        });
    }
    refresh.current = load;
    const stop = subscribeLogChanges({
      onReady: () => {
        setEventError(false);
        load();
      },
      onChange: () => {
        setEventError(false);
        load();
      },
      onError: () => setEventError(true),
    });
    load();
    return () => {
      disposed = true;
      stop();
    };
  }, [projectId, serviceId, subscriptionRevision]);

  return {
    snapshot:
      snapshot?.projectId === projectId && snapshot.serviceId === serviceId
        ? snapshot
        : null,
    error,
    eventError,
    loading,
    refresh: () => refresh.current(),
    reconnect: () => setSubscriptionRevision((value) => value + 1),
  };
}
