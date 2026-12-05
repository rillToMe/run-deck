import { useEffect, useRef, type ReactNode } from "react";
import { X } from "lucide-react";
import { IconButton, StatusIndicator } from "../../components/ui";
import type { ProjectDraft, ServiceDraft } from "../../services/tauri";
import { adapterLabels } from "./serviceFormModel";
import type { ServiceRuntimeStatus } from "../../services/runtime";
import { ProcessStatus } from "./ServiceControls";
import { HealthDetails, HealthStatus } from "./ServiceHealth";
import {
  ReadinessStatus,
  portAddress,
  readinessPolicyLabels,
} from "./ReadinessStatus";

interface ServiceDetailProps {
  service: ServiceDraft;
  project: ProjectDraft;
  actions: ReactNode;
  onClose: () => void;
  runtime?: ServiceRuntimeStatus;
}

export function ServiceDetail({
  service,
  project,
  actions,
  onClose,
  runtime,
}: ServiceDetailProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, [service.id]);
  const dependencies = service.dependencies.map(
    (id) => project.services.find((item) => item.id === id)?.name ?? id,
  );

  return (
    <section className="service-detail" aria-label="Service details">
      <div className="service-detail-header">
        <div>
          <h2 ref={heading} tabIndex={-1}>
            {service.name}
          </h2>
          <p className="workspace-help">{adapterLabels[service.adapter]}</p>
        </div>
        <IconButton
          label="Close service details"
          icon={X}
          variant="ghost"
          size="small"
          onClick={onClose}
        />
      </div>
      <div className="workspace-actions">{actions}</div>
      <dl className="service-properties">
        <div>
          <dt>Configuration</dt>
          <dd>
            <StatusIndicator label={service.enabled ? "Enabled" : "Disabled"} />
          </dd>
        </div>
        <div>
          <dt>Process state</dt>
          <dd>
            <ProcessStatus status={runtime} />
          </dd>
        </div>
        <div>
          <dt>Process ID</dt>
          <dd className="workspace-help">
            <code>{runtime?.processId ?? "Not available"}</code>
          </dd>
        </div>
        <div>
          <dt>Health</dt>
          <dd>
            <HealthStatus check={service.healthCheck} runtime={runtime} />
          </dd>
        </div>
        <div>
          <dt>Readiness</dt>
          <dd>
            <ReadinessStatus runtime={runtime} />
          </dd>
        </div>
        <div>
          <dt>Last exit</dt>
          <dd className="workspace-help">
            {runtime?.lastExit
              ? `${runtime.lastExit.success ? "Succeeded" : "Failed"} (code ${runtime.lastExit.code ?? "unavailable"})`
              : "Not available"}
          </dd>
        </div>
        <div>
          <dt>TCP ports</dt>
          <dd className="workspace-help">
            {service.ports?.length
              ? service.ports.map((port, index) => (
                  <div key={index}>
                    <code>{portAddress(port)}</code>
                  </div>
                ))
              : "Not configured"}
          </dd>
        </div>
        <div>
          <dt>Service ID</dt>
          <dd>
            <code>{service.id}</code>
          </dd>
        </div>
      </dl>
      {runtime?.lastError && (
        <p className="workspace-help service-runtime-error">
          {runtime.lastError.message}
        </p>
      )}
      {runtime?.portConflict && (
        <p className="workspace-help service-runtime-error">
          Conflicting TCP address:{" "}
          <code>{portAddress(runtime.portConflict)}</code>
        </p>
      )}
      {service.readinessPolicy && service.readinessPolicy !== "not_checked" && (
        <p className="workspace-help">
          Readiness policy: {readinessPolicyLabels[service.readinessPolicy]}
        </p>
      )}
      {service.healthCheck && (
        <HealthDetails check={service.healthCheck} runtime={runtime} />
      )}
      <section className="service-detail-section">
        <h3>Command</h3>
        <span className="workspace-help">Executable</span>
        <pre className="command-value">{service.command.executable}</pre>
        {service.command.arguments.length > 0 ? (
          <ol className="argument-list" aria-label="Command arguments">
            {service.command.arguments.map((argument, index) => (
              <li key={index}>
                <code>{argument || "(empty argument)"}</code>
              </li>
            ))}
          </ol>
        ) : (
          <p className="workspace-help">No arguments.</p>
        )}
      </section>
      <section className="service-detail-section">
        <h3>Working directory</h3>
        <code className="detail-path">
          {service.workingDirectory ?? "Inherited from the application"}
        </code>
      </section>
      <section className="service-detail-section">
        <h3>Dependencies</h3>
        {dependencies.length > 0 ? (
          <ul className="dependency-list">
            {dependencies.map((name, index) => (
              <li key={service.dependencies[index]}>{name}</li>
            ))}
          </ul>
        ) : (
          <p className="workspace-help">No dependencies.</p>
        )}
      </section>
      <section className="service-detail-section">
        <h3>Environment</h3>
        {Object.keys(service.environment).length === 0 ? (
          <p className="workspace-help">No environment overrides.</p>
        ) : (
          <ul className="environment-summary">
            {Object.entries(service.environment).map(([name, value]) => (
              <li key={name}>
                <code>{name}</code>
                <span className="workspace-help">
                  {value.type === "secret_ref"
                    ? "Secret reference"
                    : "Value configured"}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </section>
  );
}
