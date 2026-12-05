import { StatusIndicator, type Tone } from "../../components/ui";
import type { HealthCheck } from "../../services/tauri";
import type {
  HealthSnapshot,
  ServiceRuntimeStatus,
} from "../../services/runtime";

const healthLabels: Record<
  HealthSnapshot["state"],
  { label: string; tone: Tone }
> = {
  unknown: { label: "Unknown", tone: "neutral" },
  healthy: { label: "Healthy", tone: "success" },
  degraded: { label: "Degraded", tone: "warning" },
  unhealthy: { label: "Unhealthy", tone: "danger" },
};

const issueLabels = {
  timeout: "The check timed out.",
  connection_failed: "The connection could not be established.",
  unexpected_http_status: "The endpoint returned an unexpected HTTP status.",
  check_failed: "The configured check could not complete.",
};

export function HealthStatus({
  check,
  runtime,
}: {
  check?: HealthCheck | null;
  runtime?: ServiceRuntimeStatus;
}) {
  if (!check) return <StatusIndicator label="Not configured" />;
  return (
    <StatusIndicator {...healthLabels[runtime?.health.state ?? "unknown"]} />
  );
}

export function HealthDetails({
  check,
  runtime,
}: {
  check: HealthCheck;
  runtime?: ServiceRuntimeStatus;
}) {
  const { probe } = check;
  const health = runtime?.health;
  const checked =
    health?.checkedAtUnixMs != null
      ? new Date(health.checkedAtUnixMs).toISOString()
      : null;
  const host =
    "host" in probe && probe.host.includes(":")
      ? `[${probe.host}]`
      : "host" in probe
        ? probe.host
        : "";
  const target =
    probe.type === "process_alive"
      ? "Process alive"
      : probe.type === "tcp"
        ? `TCP ${host}:${probe.port}`
        : `${probe.https ? "HTTPS" : "HTTP"} ${host}:${probe.port}${probe.path}`;

  return (
    <section className="service-detail-section" aria-label="Health monitoring">
      <h3>Health monitoring</h3>
      <p className="command-value">
        <code>{target}</code>
      </p>
      <p className="workspace-help">
        Interval {check.intervalMs} ms · Timeout {check.timeoutMs} ms · Failure
        retries {check.retries}
      </p>
      <p className="workspace-help">
        {checked ? (
          <>
            Last checked{" "}
            <time dateTime={checked}>
              {checked.replace("T", " ").replace("Z", " UTC")}
            </time>
          </>
        ) : runtime?.state === "running" ? (
          "Waiting for the first check."
        ) : (
          "Checks run while the service is running."
        )}
      </p>
      {health?.issue && (
        <p className="workspace-help">
          {issueLabels[health.issue]} Consecutive failures:{" "}
          {health.consecutiveFailures}.
        </p>
      )}
    </section>
  );
}
