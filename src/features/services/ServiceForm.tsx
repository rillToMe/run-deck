import { useEffect, useId, useRef, useState, type ReactElement } from "react";
import { Plus, Trash2 } from "lucide-react";
import {
  Button,
  Dialog,
  IconButton,
  Message,
  SelectField,
  TextAreaField,
  TextField,
} from "../../components/ui";
import type {
  AdapterKind,
  ProjectDraft,
  ServiceDraft,
} from "../../services/tauri";
import { projectErrorMessage } from "../projects/projectErrors";
import { EnvironmentEditor } from "./EnvironmentEditor";
import { HealthCheckFields } from "./HealthCheckFields";
import { StartupFields } from "./StartupFields";
import {
  serviceDraft,
  serviceFormValues,
  validateServiceForm,
  withService,
  type ServiceFormErrors,
  type ServiceFormValues,
} from "./serviceFormModel";

interface ServiceFormProps {
  project: ProjectDraft;
  service?: ServiceDraft;
  trigger: ReactElement;
  onSave: (project: ProjectDraft, create: boolean) => Promise<void>;
  onSaved?: (id: string) => void;
}

export function ServiceForm({
  project,
  service,
  trigger,
  onSave,
  onSaved,
}: ServiceFormProps) {
  const [open, setOpen] = useState(false);
  const [values, setValues] = useState(() => serviceFormValues(service));
  const [errors, setErrors] = useState<ServiceFormErrors>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const formId = useId();

  useEffect(() => {
    if (Object.keys(errors).length > 0)
      formRef.current
        ?.querySelector<HTMLElement>("[aria-invalid='true']")
        ?.focus();
  }, [errors]);

  function changeOpen(next: boolean) {
    if (next) {
      setValues(serviceFormValues(service));
      setErrors({});
      setFailure(null);
    }
    setOpen(next);
  }

  function change(changes: Partial<ServiceFormValues>) {
    setValues((current) => ({ ...current, ...changes }));
    setErrors({});
    setFailure(null);
  }

  async function submit() {
    if (pending) return;
    const validation = validateServiceForm(values);
    setErrors(validation);
    if (Object.keys(validation).length > 0) return;
    setPending(true);
    setFailure(null);
    try {
      await onSave(withService(project, serviceDraft(values)), false);
      setOpen(false);
      onSaved?.(values.id);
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
      title={service ? "Edit service" : "Add service"}
      description="Configure an executable and separate arguments. Saving configuration does not run a command."
      initialFocusRef={nameRef}
      busy={pending}
      size="wide"
      actions={
        <>
          <Button disabled={pending} onClick={() => setOpen(false)}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            form={formId}
            loading={pending}
          >
            Save service
          </Button>
        </>
      }
    >
      <form
        ref={formRef}
        id={formId}
        className="workspace-form"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        {failure && (
          <Message title="Could not save service" tone="danger">
            {failure}
          </Message>
        )}
        <div className="workspace-form-columns">
          <TextField
            ref={nameRef}
            label="Service name"
            value={values.name}
            error={errors.name}
            required
            disabled={pending}
            onChange={(event) => change({ name: event.currentTarget.value })}
            autoComplete="off"
          />
          <SelectField
            label="Adapter"
            value={values.adapter}
            disabled={pending}
            onChange={(event) =>
              change({ adapter: event.currentTarget.value as AdapterKind })
            }
          >
            <option value="native_process">Native process</option>
            <option
              value="ssh_tunnel"
              disabled={service?.adapter !== "ssh_tunnel"}
            >
              SSH tunnel
            </option>
            <option
              value="http_tunnel"
              disabled={service?.adapter !== "http_tunnel"}
            >
              HTTP tunnel
            </option>
          </SelectField>
        </div>
        <TextField
          label="Executable"
          value={values.executable}
          error={errors.executable}
          required
          disabled={pending}
          onChange={(event) =>
            change({ executable: event.currentTarget.value })
          }
          description="Enter a path or executable name. Arguments belong in the fields below."
          spellCheck={false}
          autoComplete="off"
          className="font-mono"
        />
        <fieldset className="service-form-section" disabled={pending}>
          <legend>Arguments</legend>
          <p className="workspace-help">
            Each field is one exact argument, including spaces. No shell parsing
            is applied.
          </p>
          {values.arguments.map((argument, index) => (
            <div className="argument-row" key={argument.key}>
              <TextAreaField
                label={`Argument ${index + 1}`}
                value={argument.value}
                rows={1}
                disabled={pending}
                className="font-mono argument-value"
                onChange={(event) =>
                  change({
                    arguments: values.arguments.map((item) =>
                      item.key === argument.key
                        ? { ...item, value: event.currentTarget.value }
                        : item,
                    ),
                  })
                }
                spellCheck={false}
              />
              <IconButton
                label={`Remove argument ${index + 1}`}
                icon={Trash2}
                variant="ghost"
                disabled={pending}
                onClick={() =>
                  change({
                    arguments: values.arguments.filter(
                      (item) => item.key !== argument.key,
                    ),
                  })
                }
              />
            </div>
          ))}
          <Button
            size="small"
            disabled={pending}
            onClick={() =>
              change({
                arguments: [
                  ...values.arguments,
                  { key: crypto.randomUUID(), value: "" },
                ],
              })
            }
          >
            <Plus aria-hidden="true" /> Add argument
          </Button>
        </fieldset>
        <TextField
          label="Working directory"
          value={values.workingDirectory}
          disabled={pending}
          onChange={(event) =>
            change({ workingDirectory: event.currentTarget.value })
          }
          description="Optional. Leave empty to inherit the application working directory."
          spellCheck={false}
          autoComplete="off"
          className="font-mono"
        />
        <label className="workspace-checkbox">
          <input
            type="checkbox"
            checked={values.enabled}
            disabled={pending}
            onChange={(event) =>
              change({ enabled: event.currentTarget.checked })
            }
          />
          Include in Run All
        </label>
        <fieldset className="service-form-section" disabled={pending}>
          <legend>Dependencies</legend>
          {project.services.filter((item) => item.id !== values.id).length ===
            0 && (
            <p className="workspace-help">No other services are configured.</p>
          )}
          <div className="dependency-options">
            {project.services
              .filter((item) => item.id !== values.id)
              .map((item) => (
                <label className="workspace-checkbox" key={item.id}>
                  <input
                    type="checkbox"
                    checked={values.dependencies.includes(item.id)}
                    disabled={pending}
                    onChange={(event) =>
                      change({
                        dependencies: event.currentTarget.checked
                          ? [...values.dependencies, item.id]
                          : values.dependencies.filter((id) => id !== item.id),
                      })
                    }
                  />
                  <span>
                    {item.name}
                    {!item.enabled && (
                      <span className="workspace-help"> (disabled)</span>
                    )}
                  </span>
                </label>
              ))}
          </div>
        </fieldset>
        <HealthCheckFields
          values={values.health}
          errors={errors}
          disabled={pending}
          onChange={(health) => change({ health })}
        />
        <EnvironmentEditor
          fields={values.environment}
          errors={errors}
          disabled={pending}
          onChange={(environment) => change({ environment })}
        />
        <StartupFields
          readiness={values.readinessPolicy}
          ports={values.ports}
          healthConfigured={values.health.type !== "none"}
          errors={errors}
          disabled={pending}
          onReadinessChange={(readinessPolicy) => change({ readinessPolicy })}
          onPortsChange={(ports) => change({ ports })}
        />
      </form>
    </Dialog>
  );
}
