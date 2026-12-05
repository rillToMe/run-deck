import { Plus, Trash2 } from "lucide-react";
import {
  Button,
  IconButton,
  SelectField,
  TextField,
} from "../../components/ui";
import type { ReadinessPolicy } from "../../services/tauri";
import type { PortField, ServiceFormErrors } from "./serviceFormModel";

interface StartupFieldsProps {
  readiness: ReadinessPolicy;
  ports: PortField[];
  healthConfigured: boolean;
  errors: ServiceFormErrors;
  disabled: boolean;
  onReadinessChange: (policy: ReadinessPolicy) => void;
  onPortsChange: (ports: PortField[]) => void;
}

export function StartupFields({
  readiness,
  ports,
  healthConfigured,
  errors,
  disabled,
  onReadinessChange,
  onPortsChange,
}: StartupFieldsProps) {
  return (
    <fieldset className="service-form-section" disabled={disabled}>
      <legend>Startup checks</legend>
      <SelectField
        label="Readiness policy"
        value={readiness}
        error={errors.readinessPolicy}
        disabled={disabled}
        onChange={(event) =>
          onReadinessChange(event.currentTarget.value as ReadinessPolicy)
        }
      >
        <option value="not_checked">Not checked</option>
        <option value="process_running">Process running</option>
        <option value="health_check" disabled={!healthConfigured}>
          Health check
        </option>
      </SelectField>
      <p className="workspace-help">
        Health check waits for a successful check before starting dependent
        services. Process running explicitly accepts a running process. Not
        checked keeps the existing process-based dependency behavior.
      </p>
      <p className="workspace-help">
        Declare TCP addresses this command will bind. DevDeck checks
        availability before startup. These fields do not change the command or
        its port settings.
      </p>
      {ports.map((port, index) => (
        <div className="argument-row" key={port.key}>
          <div className="workspace-form-columns">
            <TextField
              label={`Listen address ${index + 1}`}
              value={port.host}
              error={errors[`port-host-${port.key}`]}
              disabled={disabled}
              required
              autoComplete="off"
              spellCheck={false}
              onChange={(event) =>
                onPortsChange(
                  ports.map((item) =>
                    item.key === port.key
                      ? { ...item, host: event.currentTarget.value }
                      : item,
                  ),
                )
              }
            />
            <TextField
              label={`TCP port ${index + 1}`}
              type="number"
              min={1}
              max={65535}
              step={1}
              value={port.port}
              error={errors[`port-number-${port.key}`]}
              disabled={disabled}
              required
              onChange={(event) =>
                onPortsChange(
                  ports.map((item) =>
                    item.key === port.key
                      ? { ...item, port: event.currentTarget.value }
                      : item,
                  ),
                )
              }
            />
          </div>
          <IconButton
            label={`Remove TCP port ${index + 1}`}
            icon={Trash2}
            variant="ghost"
            disabled={disabled}
            onClick={() =>
              onPortsChange(ports.filter((item) => item.key !== port.key))
            }
          />
        </div>
      ))}
      <Button
        size="small"
        disabled={disabled || ports.length >= 32}
        onClick={() =>
          onPortsChange([
            ...ports,
            { key: crypto.randomUUID(), host: "127.0.0.1", port: "" },
          ])
        }
      >
        <Plus aria-hidden="true" /> Add TCP port
      </Button>
    </fieldset>
  );
}
