import { useEffect, useRef, useState, type ReactNode } from "react";
import { FolderOpen, Play, Plus, RefreshCw, Square } from "lucide-react";
import {
  Button,
  EmptyState,
  IconButton,
  LoadingState,
  Message,
  SelectField,
  Tooltip,
} from "./components/ui";
import {
  Sidebar,
  viewLabels,
  type WorkspaceView,
} from "./components/layout/Sidebar";
import { Dashboard } from "./features/dashboard/Dashboard";
import { ProjectForm } from "./features/projects/ProjectForm";
import { ProjectsView } from "./features/projects/ProjectsView";
import { useProjects } from "./features/projects/useProjects";
import { ServicesView } from "./features/services/ServicesView";
import { useProjectRuntime } from "./features/services/useProjectRuntime";
import { RuntimeFeedback } from "./features/services/RuntimeFeedback";
import { LogsView } from "./features/logs/LogsView";
import "./styles/workspace.css";

function App() {
  const workspace = useProjects();
  const [view, setView] = useState<WorkspaceView>("dashboard");
  const [selectedServiceId, setSelectedServiceId] = useState<string | null>(
    null,
  );
  const projectSelectRef = useRef<HTMLSelectElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const serviceTrigger = useRef<HTMLButtonElement | null>(null);
  const project = workspace.project;
  const runtime = useProjectRuntime(project);
  const disabled =
    workspace.busy ||
    workspace.projectState !== "ready" ||
    workspace.listState !== "ready";

  useEffect(() => {
    setSelectedServiceId(null);
  }, [workspace.selectedId]);
  useEffect(() => {
    document.title = `${viewLabels[view]} · DevDeck`;
  }, [view]);

  function navigate(next: WorkspaceView) {
    setView(next);
    heading.current?.focus();
  }

  function selectService(id: string, trigger: HTMLButtonElement) {
    serviceTrigger.current = trigger;
    setSelectedServiceId(id);
    setView("services");
  }

  function closeService() {
    setSelectedServiceId(null);
    if (serviceTrigger.current?.isConnected) serviceTrigger.current.focus();
    else heading.current?.focus();
  }

  const createProjectTrigger = (
    <ProjectForm
      trigger={<Button variant="primary">Create a project</Button>}
      onSave={workspace.save}
      onSaved={() => setView("dashboard")}
    />
  );
  let content: ReactNode = null;
  if (view === "projects") {
    content = (
      <ProjectsView
        workspace={workspace}
        disabled={
          disabled ||
          !runtime.snapshot?.canEditConfiguration ||
          runtime.pending.length > 0
        }
        returnFocusRef={heading}
        onOpen={(id) => {
          workspace.select(id);
          navigate("dashboard");
        }}
      />
    );
  } else if (project) {
    content =
      view === "dashboard" ? (
        <Dashboard
          project={project}
          onSelectService={selectService}
          runtime={runtime.snapshot}
        />
      ) : view === "logs" ? (
        <LogsView
          project={project}
          selectedId={selectedServiceId}
          onSelect={setSelectedServiceId}
          returnFocusRef={heading}
        />
      ) : (
        <ServicesView
          project={project}
          disabled={disabled}
          selectedId={selectedServiceId}
          onSelect={selectService}
          onClose={closeService}
          onSave={workspace.save}
          onSaved={setSelectedServiceId}
          returnFocusRef={heading}
          runtime={runtime}
          onViewLogs={(id) => {
            setSelectedServiceId(id);
            navigate("logs");
          }}
        />
      );
  } else if (
    workspace.listState === "ready" &&
    workspace.projectState === "ready"
  ) {
    content = (
      <EmptyState
        icon={FolderOpen}
        title="Set up your first project"
        description="Register an existing source directory, then add the services you use for development."
        action={createProjectTrigger}
      />
    );
  }

  return (
    <div className="workspace">
      <a className="workspace-skip-link" href="#workspace-content">
        Skip to main content
      </a>
      <Sidebar view={view} onNavigate={navigate} disabled={workspace.busy} />
      <header className="workspace-bar">
        <div className="workspace-breadcrumb">
          <span>Workspace</span>
          <span aria-hidden="true">/</span>
          <span>{viewLabels[view]}</span>
        </div>
        <div className="workspace-bar-actions">
          <SelectField
            ref={projectSelectRef}
            label="Project"
            value={workspace.selectedId ?? ""}
            disabled={
              workspace.busy ||
              workspace.listState === "loading" ||
              workspace.projects.length === 0
            }
            onChange={(event) => workspace.select(event.currentTarget.value)}
          >
            {workspace.projects.length === 0 && (
              <option value="">
                {workspace.listState === "loading"
                  ? "Loading projects…"
                  : "No project selected"}
              </option>
            )}
            {workspace.projects.map((item) => (
              <option value={item.id} key={item.id}>
                {item.name}
              </option>
            ))}
          </SelectField>
          <Tooltip content="Refresh projects and selected configuration">
            <IconButton
              label="Refresh workspace"
              icon={RefreshCw}
              variant="ghost"
              disabled={
                workspace.busy ||
                workspace.listState === "loading" ||
                workspace.projectState === "loading"
              }
              onClick={workspace.refresh}
            />
          </Tooltip>
        </div>
      </header>
      <main
        id="workspace-content"
        className="workspace-content"
        data-view={view}
        tabIndex={-1}
      >
        <div className="workspace-page-heading">
          <div>
            <h1 ref={heading} tabIndex={-1}>
              {viewLabels[view]}
            </h1>
            <p>
              {view === "projects"
                ? "Manage your development workspaces."
                : view === "services"
                  ? "Inspect and configure the selected project's services."
                  : view === "logs"
                    ? "Read saved service output and follow new logs."
                    : "Your selected project at a glance."}
            </p>
          </div>
          <div className="workspace-actions">
            {view !== "projects" && project && (
              <>
                <Button
                  disabled={
                    disabled ||
                    runtime.pending.length > 0 ||
                    !runtime.snapshot?.canRunAll
                  }
                  onClick={() => {
                    void runtime.execute("run_all");
                  }}
                >
                  <Play aria-hidden="true" />
                  Run All
                </Button>
                <Button
                  disabled={
                    disabled ||
                    runtime.pending.includes("stop_all") ||
                    !runtime.snapshot?.canStopAll
                  }
                  onClick={() => {
                    void runtime.execute("stop_all");
                  }}
                >
                  <Square aria-hidden="true" />
                  Stop All
                </Button>
              </>
            )}
            <ProjectForm
              trigger={
                <Button
                  variant="primary"
                  disabled={workspace.busy || workspace.listState === "loading"}
                >
                  <Plus aria-hidden="true" />
                  New project
                </Button>
              }
              onSave={workspace.save}
              onSaved={() => setView("dashboard")}
            />
          </div>
        </div>
        {project && (
          <>
            <RuntimeFeedback runtime={runtime} project={project} />
            {runtime.snapshot && !runtime.snapshot.canEditConfiguration && (
              <p className="workspace-help runtime-configuration-notice">
                Stop all services before editing project or service
                configuration.
              </p>
            )}
          </>
        )}
        {workspace.updatesState === "error" && (
          <div className="workspace-error">
            <Message
              title="Automatic project updates unavailable"
              tone="warning"
            >
              Refresh manually or reconnect to receive project changes.
            </Message>
            <Button size="small" onClick={workspace.reconnectUpdates}>
              Reconnect updates
            </Button>
          </div>
        )}
        {workspace.listError && (
          <div className="workspace-error">
            <Message title="Could not load projects" tone="danger">
              {workspace.listError}
            </Message>
            <Button
              size="small"
              disabled={workspace.busy}
              onClick={workspace.refresh}
            >
              Retry loading projects
            </Button>
          </div>
        )}
        {workspace.projectError && (
          <div className="workspace-error">
            <Message title="Could not load selected project" tone="danger">
              {workspace.projectError}
            </Message>
            <Button
              size="small"
              disabled={workspace.busy}
              onClick={workspace.refresh}
            >
              Retry selected project
            </Button>
          </div>
        )}
        {(workspace.listState === "loading" ||
          workspace.projectState === "loading") && (
          <LoadingState
            label={
              workspace.listState === "loading"
                ? "Loading projects…"
                : "Loading project configuration…"
            }
          />
        )}
        {content}
      </main>
      <footer className="workspace-status" aria-label="Application status">
        <span>
          {workspace.busy
            ? "Saving configuration…"
            : workspace.listState === "loading"
              ? "Loading workspace…"
              : workspace.listState === "error"
                ? "Project list unavailable"
                : `${workspace.projects.length} ${workspace.projects.length === 1 ? "project" : "projects"} registered`}
        </span>
        <span>
          {project
            ? `${project.services.length} services configured`
            : "No project selected"}
        </span>
      </footer>
    </div>
  );
}

export default App;
