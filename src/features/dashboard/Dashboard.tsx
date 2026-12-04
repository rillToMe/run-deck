import { Activity, FolderOpen } from "lucide-react";
import { EmptyState, StatusIndicator } from "../../components/ui";
import type { ProjectDraft } from "../../services/tauri";
import { ServiceList } from "../services/ServiceList";

interface DashboardProps {
  project: ProjectDraft;
  onSelectService: (id: string, trigger: HTMLButtonElement) => void;
}

export function Dashboard({ project, onSelectService }: DashboardProps) {
  return (
    <div className="dashboard">
      <section className="project-overview" aria-label="Selected project">
        <div className="project-overview-identity">
          <FolderOpen aria-hidden="true" />
          <div>
            <h2>{project.name}</h2>
            <code>{project.rootDirectory}</code>
          </div>
          <StatusIndicator label="Configuration loaded" />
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
            <dd className="metric-unavailable">Not available</dd>
          </div>
          <div>
            <dt>Failed services</dt>
            <dd className="metric-unavailable">Not available</dd>
          </div>
        </dl>
        <p className="workspace-help">
          Live service activity is not available for this workspace.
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
        <ServiceList services={project.services} onSelect={onSelectService} />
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
