import { Button, LoadingState, Message } from "../../components/ui";
import type { ProjectDraft } from "../../services/tauri";
import type { RuntimeAction } from "../../services/runtime";
import type { ProjectRuntime } from "./useProjectRuntime";

export const actionLabels: Record<RuntimeAction, string> = {
  start: "Start service",
  stop: "Stop service",
  restart: "Restart service",
  run_all: "Run All",
  stop_all: "Stop All",
};

export function RuntimeFeedback({
  runtime,
  project,
}: {
  runtime: ProjectRuntime;
  project: ProjectDraft;
}) {
  const status = runtime.snapshot;
  const result = status?.lastResult;
  return (
    <div className="runtime-feedback">
      {status?.executionUnavailable && (
        <Message title="Service execution unavailable" tone="warning">
          {status.executionUnavailable}
        </Message>
      )}
      {runtime.error && (
        <div className="workspace-error">
          <Message title="Service state or operation unavailable" tone="danger">
            {runtime.error}
          </Message>
          <Button size="small" onClick={runtime.refresh}>
            Refresh service state
          </Button>
        </div>
      )}
      {runtime.eventError && (
        <div className="workspace-error">
          <Message title="Live service updates unavailable" tone="warning">
            Refresh service state manually or reconnect updates.
          </Message>
          <Button size="small" onClick={runtime.reconnect}>
            Reconnect service updates
          </Button>
        </div>
      )}
      {status?.shutdownFailed && (
        <Message title="DevDeck could not finish closing" tone="danger">
          Some managed services could not be stopped. Retry Stop All before
          closing again.
        </Message>
      )}
      {status?.closing ? (
        <LoadingState label="Stopping managed services before closing…" />
      ) : status?.operation ? (
        <LoadingState
          label={`${actionLabels[status.operation.action]} in progress…`}
        />
      ) : runtime.pending.length > 0 ? (
        <LoadingState label="Waiting for service operation…" />
      ) : null}
      {result && !status?.operation && (
        <Message
          title={`${actionLabels[result.action]} ${result.outcome === "succeeded" ? "completed" : result.outcome === "partial" ? "partially completed" : result.outcome === "cancelled" ? "cancelled" : "failed"}`}
          tone={
            result.outcome === "succeeded"
              ? "success"
              : result.outcome === "cancelled"
                ? "warning"
                : "danger"
          }
        >
          {result.issues.length > 0 && (
            <ul>
              {result.issues.map((issue, index) => (
                <li key={index}>
                  {issue.serviceId
                    ? `${project.services.find((service) => service.id === issue.serviceId)?.name ?? issue.serviceId}: `
                    : ""}
                  {issue.message}
                </li>
              ))}
            </ul>
          )}
        </Message>
      )}
    </div>
  );
}
