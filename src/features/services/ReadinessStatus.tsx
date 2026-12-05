import { StatusIndicator, type Tone } from "../../components/ui";
import type {
  ReadinessState,
  ServiceRuntimeStatus,
} from "../../services/runtime";
import type { ListenPort, ReadinessPolicy } from "../../services/tauri";

const readinessLabels: Record<ReadinessState, { label: string; tone: Tone }> = {
  not_checked: { label: "Not checked", tone: "neutral" },
  waiting: { label: "Waiting for readiness", tone: "information" },
  ready: { label: "Ready", tone: "success" },
  not_ready: { label: "Not ready", tone: "warning" },
};

export const readinessPolicyLabels: Record<ReadinessPolicy, string> = {
  not_checked: "Not checked",
  process_running: "Process running",
  health_check: "Health check",
};

export function ReadinessStatus({
  runtime,
}: {
  runtime?: ServiceRuntimeStatus;
}) {
  if (!runtime) return <StatusIndicator label="Readiness unavailable" />;
  return (
    <StatusIndicator
      {...readinessLabels[runtime.readiness]}
      tone={
        runtime.state === "stopped"
          ? "neutral"
          : readinessLabels[runtime.readiness].tone
      }
    />
  );
}

export function portAddress(port: ListenPort): string {
  return `${port.host.includes(":") ? `[${port.host}]` : port.host}:${port.port}`;
}
