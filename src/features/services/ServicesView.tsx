import { useEffect, useState, type RefObject } from "react";
import { Pencil, Plus, TerminalSquare, Trash2 } from "lucide-react";
import { Button, TextField } from "../../components/ui";
import type { ProjectDraft } from "../../services/tauri";
import { RemovalDialog } from "../projects/RemovalDialog";
import { ServiceDetail } from "./ServiceDetail";
import { ServiceForm } from "./ServiceForm";
import { ServiceList } from "./ServiceList";
import { ServiceControls } from "./ServiceControls";
import type { ProjectRuntime } from "./useProjectRuntime";

interface ServicesViewProps {
  project: ProjectDraft;
  disabled: boolean;
  selectedId: string | null;
  onSelect: (id: string, trigger: HTMLButtonElement) => void;
  onClose: () => void;
  onSaved: (id: string) => void;
  onSave: (draft: ProjectDraft, create: boolean) => Promise<void>;
  returnFocusRef: RefObject<HTMLElement | null>;
  runtime: ProjectRuntime;
  onViewLogs: (id: string) => void;
}

export function ServicesView({
  project,
  disabled,
  selectedId,
  onSelect,
  onClose,
  onSaved,
  onSave,
  returnFocusRef,
  runtime,
  onViewLogs,
}: ServicesViewProps) {
  const [query, setQuery] = useState("");
  useEffect(() => {
    setQuery("");
  }, [project.id]);
  const selected = project.services.find(
    (service) => service.id === selectedId,
  );
  const dependents = selected
    ? project.services.filter((service) =>
        service.dependencies.includes(selected.id),
      )
    : [];
  const editDisabled =
    disabled ||
    !runtime.snapshot?.canEditConfiguration ||
    runtime.pending.length > 0;

  return (
    <>
      <div className="services-toolbar">
        <TextField
          label="Search services"
          value={query}
          onChange={(event) => setQuery(event.currentTarget.value)}
          placeholder="Name or executable"
        />
        <ServiceForm
          project={project}
          trigger={
            <Button variant="primary" disabled={editDisabled}>
              <Plus aria-hidden="true" />
              Add service
            </Button>
          }
          onSave={onSave}
          onSaved={onSaved}
        />
      </div>
      <div className="service-workbench" data-details={Boolean(selected)}>
        <div className="service-list-pane">
          <ServiceList
            services={project.services.filter((service) =>
              `${service.name} ${service.command.executable}`
                .toLocaleLowerCase()
                .includes(query.toLocaleLowerCase()),
            )}
            selectedId={selectedId}
            filtered={Boolean(query)}
            onSelect={onSelect}
            runtime={runtime.snapshot}
          />
        </div>
        {selected && (
          <ServiceDetail
            project={project}
            service={selected}
            onClose={onClose}
            runtime={runtime.snapshot?.services.find(
              (status) => status.serviceId === selected.id,
            )}
            actions={
              <>
                <ServiceControls
                  runtime={runtime}
                  serviceId={selected.id}
                  disabled={disabled}
                />
                <Button size="small" onClick={() => onViewLogs(selected.id)}>
                  <TerminalSquare aria-hidden="true" />
                  View logs
                </Button>
                <p className="workspace-help">
                  Start includes required dependencies. Stop and restart stop
                  dependent services first; restart leaves dependents waiting
                  for manual start.
                </p>
                <ServiceForm
                  key={selected.id}
                  project={project}
                  service={selected}
                  trigger={
                    <Button size="small" disabled={editDisabled}>
                      <Pencil aria-hidden="true" />
                      Edit service
                    </Button>
                  }
                  onSave={onSave}
                />
                {dependents.length > 0 ? (
                  <div className="service-removal-blocked">
                    <Button size="small" variant="danger" disabled>
                      Remove service
                    </Button>
                    <p className="workspace-help">
                      Required by{" "}
                      {dependents.map((service) => service.name).join(", ")}.
                      Remove those dependencies first.
                    </p>
                  </div>
                ) : (
                  <RemovalDialog
                    title={`Remove ${selected.name}?`}
                    description="This removes the service configuration from this project. Source files are kept."
                    confirmLabel="Remove service"
                    trigger={
                      <Button
                        size="small"
                        variant="danger"
                        disabled={editDisabled}
                      >
                        <Trash2 aria-hidden="true" />
                        Remove service
                      </Button>
                    }
                    onConfirm={() =>
                      onSave(
                        {
                          ...project,
                          services: project.services.filter(
                            (service) => service.id !== selected.id,
                          ),
                        },
                        false,
                      )
                    }
                    onRemoved={onClose}
                    returnFocusRef={returnFocusRef}
                  />
                )}
              </>
            }
          />
        )}
      </div>
    </>
  );
}
