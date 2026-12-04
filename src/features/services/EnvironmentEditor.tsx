import { Plus, Trash2 } from "lucide-react";
import {
  Button,
  IconButton,
  SelectField,
  TextField,
} from "../../components/ui";
import {
  sensitiveEnvironmentName,
  type EnvironmentField,
  type ServiceFormErrors,
} from "./serviceFormModel";

interface EnvironmentEditorProps {
  fields: EnvironmentField[];
  errors: ServiceFormErrors;
  disabled: boolean;
  onChange: (fields: EnvironmentField[]) => void;
}

export function EnvironmentEditor({
  fields,
  errors,
  disabled,
  onChange,
}: EnvironmentEditorProps) {
  function update(key: string, changes: Partial<EnvironmentField>) {
    onChange(
      fields.map((field) =>
        field.key === key ? { ...field, ...changes } : field,
      ),
    );
  }

  return (
    <fieldset className="service-form-section" disabled={disabled}>
      <legend>Environment</legend>
      <p className="workspace-help">
        Use literal values for non-secret settings and secret references for
        credentials.
      </p>
      {fields.map((field, index) => {
        const hiddenLiteral =
          field.type === "literal" && sensitiveEnvironmentName(field.name);
        return (
          <div className="environment-row" key={field.key}>
            <TextField
              label={`Variable ${index + 1}`}
              value={field.name}
              onChange={(event) =>
                update(field.key, { name: event.currentTarget.value })
              }
              error={errors[`name-${field.key}`]}
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
            />
            <SelectField
              label={`Value type ${index + 1}`}
              value={field.type}
              onChange={(event) =>
                update(field.key, {
                  type: event.currentTarget.value as EnvironmentField["type"],
                  value: "",
                })
              }
            >
              <option value="literal">Literal value</option>
              <option value="secret_ref">Secret reference</option>
            </SelectField>
            <TextField
              label={
                field.type === "secret_ref"
                  ? `Secret reference ${index + 1}`
                  : `Value ${index + 1}`
              }
              value={hiddenLiteral ? "" : field.value}
              onChange={(event) =>
                update(field.key, { value: event.currentTarget.value })
              }
              error={errors[`value-${field.key}`]}
              description={
                hiddenLiteral
                  ? "Credential values stay hidden. Choose Secret reference to replace this value."
                  : undefined
              }
              readOnly={hiddenLiteral}
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
            />
            <IconButton
              label={`Remove variable ${index + 1}`}
              icon={Trash2}
              variant="ghost"
              disabled={disabled}
              onClick={() =>
                onChange(fields.filter((item) => item.key !== field.key))
              }
            />
          </div>
        );
      })}
      <Button
        size="small"
        disabled={disabled}
        onClick={() =>
          onChange([
            ...fields,
            { key: crypto.randomUUID(), name: "", type: "literal", value: "" },
          ])
        }
      >
        <Plus aria-hidden="true" /> Add variable
      </Button>
    </fieldset>
  );
}
