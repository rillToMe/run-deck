import { Server } from "lucide-react";
import { Button, EmptyState, StatusIndicator } from "../../components/ui";
import type { ServiceDraft } from "../../services/tauri";
import { adapterLabels } from "./serviceFormModel";

interface ServiceListProps {
  services: readonly ServiceDraft[];
  selectedId?: string | null;
  filtered?: boolean;
  onSelect: (id: string, trigger: HTMLButtonElement) => void;
}

export function ServiceList({
  services,
  selectedId,
  filtered = false,
  onSelect,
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
            <th scope="col">Configuration</th>
            <th scope="col" className="service-activity-column">
              Activity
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
              </td>
              <td className="service-adapter-column">
                {adapterLabels[service.adapter]}
              </td>
              <td>
                <StatusIndicator
                  label={service.enabled ? "Enabled" : "Disabled"}
                />
              </td>
              <td className="service-activity-column">
                <span className="workspace-help">Unavailable</span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
