import type { RefObject } from "react";
import { Pencil, Trash2 } from "lucide-react";
import { Button } from "../../components/ui";
import { ProjectForm } from "./ProjectForm";
import { ProjectList } from "./ProjectList";
import { RemovalDialog } from "./RemovalDialog";
import type { ProjectWorkspace } from "./useProjects";

interface ProjectsViewProps {
  workspace: ProjectWorkspace;
  disabled: boolean;
  onOpen: (id: string) => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}

export function ProjectsView({
  workspace,
  disabled,
  onOpen,
  returnFocusRef,
}: ProjectsViewProps) {
  const project = workspace.project;
  return (
    <>
      <ProjectList
        projects={workspace.projects}
        selectedId={workspace.selectedId}
        disabled={workspace.busy}
        onOpen={onOpen}
      />
      {project && (
        <section
          className="workspace-section project-settings"
          aria-label="Selected project settings"
        >
          <div>
            <h2>{project.name}</h2>
            <code className="detail-path">{project.rootDirectory}</code>
            <p className="workspace-help">
              Project ID <code>{project.id}</code>
            </p>
          </div>
          <div className="workspace-actions">
            <ProjectForm
              project={project}
              trigger={
                <Button disabled={disabled}>
                  <Pencil aria-hidden="true" />
                  Edit project
                </Button>
              }
              onSave={workspace.save}
            />
            <RemovalDialog
              title={`Remove ${project.name}?`}
              description="This removes the project registration and its service configuration. Source files and directories are kept."
              confirmLabel="Remove project"
              trigger={
                <Button variant="danger" disabled={disabled}>
                  <Trash2 aria-hidden="true" />
                  Remove project
                </Button>
              }
              onConfirm={() => workspace.remove(project.id)}
              returnFocusRef={returnFocusRef}
            />
          </div>
        </section>
      )}
    </>
  );
}
