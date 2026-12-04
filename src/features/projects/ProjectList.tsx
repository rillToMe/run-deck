import { FolderOpen } from "lucide-react";
import { Button, EmptyState, StatusIndicator } from "../../components/ui";
import type { ProjectSummary } from "../../services/tauri";

interface ProjectListProps {
  projects: readonly ProjectSummary[];
  selectedId: string | null;
  disabled: boolean;
  onOpen: (id: string) => void;
}

export function ProjectList({
  projects,
  selectedId,
  disabled,
  onOpen,
}: ProjectListProps) {
  if (projects.length === 0) {
    return (
      <EmptyState
        icon={FolderOpen}
        title="No projects yet"
        description="Create a project to register an existing source directory and configure its services."
      />
    );
  }
  return (
    <ul className="project-list" aria-label="Registered projects">
      {projects.map((project) => (
        <li
          key={project.id}
          className="project-row"
          data-selected={project.id === selectedId || undefined}
        >
          <FolderOpen aria-hidden="true" />
          <div className="project-row-identity">
            <span className="project-row-name">{project.name}</span>
            <code className="workspace-help">{project.id}</code>
          </div>
          <span className="workspace-help">
            {project.serviceCount}{" "}
            {project.serviceCount === 1 ? "service" : "services"}
          </span>
          {project.id === selectedId && <StatusIndicator label="Selected" />}
          <Button
            size="small"
            disabled={disabled}
            onClick={() => onOpen(project.id)}
            aria-label={`Open project ${project.name}`}
          >
            Open project
          </Button>
        </li>
      ))}
    </ul>
  );
}
