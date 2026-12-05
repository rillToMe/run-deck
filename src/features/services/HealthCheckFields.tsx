import { SelectField, TextField } from "../../components/ui";
import {
  healthNumberFields,
  type HealthFormValues,
  type ServiceFormErrors,
} from "./serviceFormModel";

interface HealthCheckFieldsProps {
  values: HealthFormValues;
  errors: ServiceFormErrors;
  disabled: boolean;
  onChange: (values: HealthFormValues) => void;
}

export function HealthCheckFields({
  values,
  errors,
  disabled,
  onChange,
}: HealthCheckFieldsProps) {
  function change(patch: Partial<HealthFormValues>) {
    onChange({ ...values, ...patch });
  }

  return (
    <fieldset className="service-form-section" disabled={disabled}>
      <legend>Health monitoring</legend>
      <SelectField
        label="Health check"
        value={values.type}
        disabled={disabled}
        onChange={(event) =>
          change({
            type: event.currentTarget.value as HealthFormValues["type"],
          })
        }
      >
        <option value="none">None</option>
        <option value="process_alive">Process alive</option>
        <option value="tcp">TCP connection</option>
        <option value="http">HTTP endpoint</option>
      </SelectField>
      {values.type !== "none" && (
        <>
          <p className="workspace-help">
            Checks run while the service is running. Failed checks do not
            restart or stop the process.
          </p>
          {values.type !== "process_alive" && (
            <div className="workspace-form-columns">
              <TextField
                label="Health host"
                value={values.host}
                error={errors["health-host"]}
                disabled={disabled}
                required
                autoComplete="off"
                spellCheck={false}
                onChange={(event) =>
                  change({ host: event.currentTarget.value })
                }
              />
              <TextField
                label="Health port"
                type="number"
                min={1}
                max={65535}
                step={1}
                value={values.port}
                error={errors["health-port"]}
                disabled={disabled}
                required
                onChange={(event) =>
                  change({ port: event.currentTarget.value })
                }
              />
            </div>
          )}
          {values.type === "http" && (
            <>
              <TextField
                label="Health path"
                value={values.path}
                error={errors["health-path"]}
                description="GET request without redirects. Enter a path without a query or credentials."
                disabled={disabled}
                required
                autoComplete="off"
                spellCheck={false}
                onChange={(event) =>
                  change({ path: event.currentTarget.value })
                }
              />
              <div className="workspace-form-columns">
                <TextField
                  label="Expected HTTP status"
                  type="number"
                  min={200}
                  max={599}
                  step={1}
                  value={values.expectedStatus}
                  error={errors["health-expectedStatus"]}
                  disabled={disabled}
                  required
                  onChange={(event) =>
                    change({ expectedStatus: event.currentTarget.value })
                  }
                />
                <SelectField
                  label="Health protocol"
                  value={values.https ? "https" : "http"}
                  disabled={disabled}
                  onChange={(event) =>
                    change({ https: event.currentTarget.value === "https" })
                  }
                >
                  <option value="http">HTTP</option>
                  <option value="https">HTTPS</option>
                </SelectField>
              </div>
            </>
          )}
          <div className="workspace-form-columns">
            {healthNumberFields.map((field) => (
              <TextField
                key={field.key}
                label={field.label}
                type="number"
                min={field.min}
                max={field.max}
                step={1}
                value={values[field.key]}
                error={errors[`health-${field.key}`]}
                disabled={disabled}
                required
                onChange={(event) =>
                  change({ [field.key]: event.currentTarget.value })
                }
              />
            ))}
          </div>
          <p className="workspace-help">
            Failures within the retry allowance show Degraded. The next failure
            shows Unhealthy. A successful check restores Healthy.
          </p>
        </>
      )}
    </fieldset>
  );
}
