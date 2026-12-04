import { useId, useRef, useState, type ReactElement } from "react";
import { Button, Dialog, Message, TextField } from "../../components/ui";
import type { ProjectDraft } from "../../services/tauri";
import { projectErrorMessage } from "./projectErrors";

interface ProjectFormProps {
  project?: ProjectDraft;
  trigger: ReactElement;
  onSave: (draft: ProjectDraft, create: boolean) => Promise<void>;
  onSaved?: () => void;
}

export function ProjectForm({
  project,
  trigger,
  onSave,
  onSaved,
}: ProjectFormProps) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [rootDirectory, setRootDirectory] = useState("");
  const [errors, setErrors] = useState<{ name?: string; root?: string }>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const projectId = useRef("");
  const nameRef = useRef<HTMLInputElement>(null);
  const rootRef = useRef<HTMLInputElement>(null);
  const formId = useId();

  function changeOpen(next: boolean) {
    if (next) {
      projectId.current = project?.id ?? crypto.randomUUID();
      setName(project?.name ?? "");
      setRootDirectory(project?.rootDirectory ?? "");
      setErrors({});
      setFailure(null);
    }
    setOpen(next);
  }

  async function submit() {
    if (pending) return;
    const next = {
      name: name.trim() ? undefined : "Enter a project name.",
      root: rootDirectory.trim()
        ? undefined
        : "Enter the project's root directory.",
    };
    setErrors(next);
    if (next.name || next.root) {
      (next.name ? nameRef : rootRef).current?.focus();
      return;
    }
    setPending(true);
    setFailure(null);
    try {
      await onSave(
        {
          id: projectId.current,
          name: name.trim(),
          rootDirectory,
          services: project?.services ?? [],
        },
        project === undefined,
      );
      setOpen(false);
      onSaved?.();
    } catch (error: unknown) {
      setFailure(projectErrorMessage(error));
    } finally {
      setPending(false);
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={changeOpen}
      trigger={trigger}
      title={project ? "Edit project" : "New project"}
      description="Register a workspace and its existing source directory. Saving does not start services."
      initialFocusRef={nameRef}
      busy={pending}
      actions={
        <>
          <Button disabled={pending} onClick={() => setOpen(false)}>
            Cancel
          </Button>
          <Button
            variant="primary"
            type="submit"
            form={formId}
            loading={pending}
          >
            {project ? "Save project" : "Create project"}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="workspace-form"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        {failure && (
          <Message title="Could not save project" tone="danger">
            {failure}
          </Message>
        )}
        <TextField
          ref={nameRef}
          label="Project name"
          value={name}
          onChange={(event) => setName(event.currentTarget.value)}
          error={errors.name}
          required
          disabled={pending}
          autoComplete="off"
        />
        <TextField
          ref={rootRef}
          label="Root directory"
          value={rootDirectory}
          onChange={(event) => setRootDirectory(event.currentTarget.value)}
          error={errors.root}
          description="Enter an existing source directory on this computer."
          required
          disabled={pending}
          spellCheck={false}
          autoComplete="off"
          className="font-mono"
        />
        {project && (
          <p className="workspace-help">
            Project ID <code>{project.id}</code>
          </p>
        )}
      </form>
    </Dialog>
  );
}
