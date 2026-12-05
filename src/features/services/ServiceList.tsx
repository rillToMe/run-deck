import { Server } from "lucide-react";
import { Button, EmptyState, StatusIndicator } from "../../components/ui";
import type { ServiceDraft } from "../../services/tauri";
import { adapterLabels } from "./serviceFormModel";
import type { ProjectRuntimeStatus } from "../../services/runtime";
import { ProcessStatus } from "./ServiceControls";
import { ReadinessStatus } from "./ReadinessStatus";

interface ServiceListProps {
  services: readonly ServiceDraft[];
  selectedId?: string | null;
  filtered?: boolean;
  onSelect: (id: string, trigger: HTMLButtonElement) => void;
  runtime?: ProjectRuntimeStatus | null;
}

export function ServiceList({
  services,
  selectedId,
  filtered = false,
  onSelect,
  runtime,
}: ServiceListProps) {
  if (services.length === 0) {
    return (
      <EmptyState
        icon={Server}
        title={filtered ? "No matching services" : "No services configured"}
        description={
          filtered
            ? "Try another service name or executable."
            : "Add a service to configure its executable, environment, and dependencies."
        }
      />
    );
  }
  return (
    <div className="service-table-scroll">
      <table className="service-table" aria-label="Configured services">
        <thead>
          <tr>
            <th scope="col">Service</th>
            <th scope="col" className="service-adapter-column">
              Adapter
            </th>
            <th scope="col" className="service-configuration-column">
              Configuration
            </th>
            <th scope="col" className="service-activity-column">
              Process
            </th>
          </tr>
        </thead>
        <tbody>
          {services.map((service) => (
            <tr
              key={service.id}
              data-selected={service.id === selectedId || undefined}
            >
              <td>
                <Button
                  variant="ghost"
                  className="service-name-button"
                  onClick={(event) => onSelect(service.id, event.currentTarget)}
                  aria-label={`View service ${service.name}`}
                  aria-pressed={service.id === selectedId}
                >
                  {service.name}
                </Button>
                <code className="service-executable">
                  {service.command.executable}
                </code>
                <span className="service-inline-configuration workspace-help">
                  {service.enabled ? "Enabled" : "Disabled"}
                </span>
              </td>
              <td className="service-adapter-column">
                {adapterLabels[service.adapter]}
              </td>
              <td className="service-configuration-column">
                <StatusIndicator
                  label={service.enabled ? "Enabled" : "Disabled"}
                />
              </td>
              <td className="service-activity-column">
                <ProcessStatus
                  status={runtime?.services.find(
                    (status) => status.serviceId === service.id,
                  )}
                />
                {service.readinessPolicy &&
                  service.readinessPolicy !== "not_checked" && (
                    <div className="service-readiness">
                      <ReadinessStatus
                        runtime={runtime?.services.find(
                          (status) => status.serviceId === service.id,
                        )}
                      />
                    </div>
                  )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
