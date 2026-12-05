import { Activity, FolderOpen } from "lucide-react";
import { EmptyState, StatusIndicator } from "../../components/ui";
import type { ProjectDraft } from "../../services/tauri";
import { ServiceList } from "../services/ServiceList";
import type { ProjectRuntimeStatus } from "../../services/runtime";

interface DashboardProps {
  project: ProjectDraft;
  onSelectService: (id: string, trigger: HTMLButtonElement) => void;
  runtime: ProjectRuntimeStatus | null;
}

export function Dashboard({
  project,
  onSelectService,
  runtime,
}: DashboardProps) {
  const active = runtime?.services.filter(
    (service) => service.state === "running",
  ).length;
  const failed = runtime?.services.filter(
    (service) => service.state === "failed",
  ).length;
  const projectStatus = !runtime
    ? "State unavailable"
    : runtime.operation
      ? "Operation in progress"
      : failed
        ? "Services failed"
        : active
          ? "Processes running"
          : "Stopped";
  return (
    <div className="dashboard">
      <section className="project-overview" aria-label="Selected project">
        <div className="project-overview-identity">
          <FolderOpen aria-hidden="true" />
          <div>
            <h2>{project.name}</h2>
            <code>{project.rootDirectory}</code>
          </div>
          <StatusIndicator
            label={projectStatus}
            tone={failed ? "danger" : active ? "success" : "neutral"}
          />
        </div>
        <dl className="workspace-metrics">
          <div>
            <dt>Services</dt>
            <dd>{project.services.length}</dd>
          </div>
          <div>
            <dt>Included in Run All</dt>
            <dd>
              {project.services.filter((service) => service.enabled).length}
            </dd>
          </div>
          <div>
            <dt>Active services</dt>
            <dd className={runtime ? undefined : "metric-unavailable"}>
              {active ?? "Not available"}
            </dd>
          </div>
          <div>
            <dt>Failed services</dt>
            <dd className={runtime ? undefined : "metric-unavailable"}>
              {failed ?? "Not available"}
            </dd>
          </div>
        </dl>
        <p className="workspace-help">
          Running reports process activity. Readiness has not been checked.
        </p>
      </section>
      <section
        className="workspace-section"
        aria-labelledby="dashboard-services"
      >
        <div className="workspace-section-heading">
          <h2 id="dashboard-services">Services</h2>
          <span className="workspace-help">
            {project.services.length} configured
          </span>
        </div>
        <ServiceList
          services={project.services}
          onSelect={onSelectService}
          runtime={runtime}
        />
      </section>
      <section
        className="workspace-section"
        aria-labelledby="dashboard-activity"
      >
        <h2 id="dashboard-activity">Recent activity</h2>
        <EmptyState
          icon={Activity}
          title="No activity data"
          description="Execution events are not available for this workspace."
        />
      </section>
    </div>
  );
}
