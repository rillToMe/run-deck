import { Play, RotateCw, Square } from "lucide-react";
import { Button, StatusIndicator } from "../../components/ui";
import type {
  ProcessState,
  ServiceRuntimeStatus,
} from "../../services/runtime";
import type { ProjectRuntime } from "./useProjectRuntime";

const stateLabels: Record<ProcessState, string> = {
  stopped: "Stopped",
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  failed: "Failed",
};

export function ProcessStatus({ status }: { status?: ServiceRuntimeStatus }) {
  if (!status) return <StatusIndicator label="State unavailable" />;
  return (
    <StatusIndicator
      label={stateLabels[status.state]}
      tone={
        status.state === "failed"
          ? "danger"
          : status.state === "running"
            ? "success"
            : status.state === "starting"
              ? "information"
              : status.state === "stopping"
                ? "warning"
                : "neutral"
      }
    />
  );
}

export function ServiceControls({
  runtime,
  serviceId,
  disabled,
}: {
  runtime: ProjectRuntime;
  serviceId: string;
  disabled: boolean;
}) {
  const status = runtime.snapshot?.services.find(
    (service) => service.serviceId === serviceId,
  );
  const pending = runtime.pending.length > 0;
  return (
    <div className="workspace-actions" aria-label="Service controls">
      <Button
        size="small"
        disabled={disabled || pending || !status?.canStart}
        onClick={() => {
          void runtime.execute("start", serviceId);
        }}
      >
        <Play aria-hidden="true" />
        Start
      </Button>
      <Button
        size="small"
        disabled={disabled || pending || !status?.canStop}
        onClick={() => {
          void runtime.execute("stop", serviceId);
        }}
      >
        <Square aria-hidden="true" />
        Stop
      </Button>
      <Button
        size="small"
        disabled={disabled || pending || !status?.canRestart}
        onClick={() => {
          void runtime.execute("restart", serviceId);
        }}
      >
        <RotateCw aria-hidden="true" />
        Restart
      </Button>
    </div>
  );
}
