import { useId, type ComponentProps, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";

interface FieldProps {
  label: string;
  description?: string;
  error?: string;
}

interface FieldControlProps {
  id: string;
  "aria-describedby"?: string;
  "aria-invalid"?: ComponentProps<"input">["aria-invalid"];
}

interface FieldFrameProps extends FieldProps {
  id?: string;
  describedBy?: string;
  invalid?: ComponentProps<"input">["aria-invalid"];
  children: (props: FieldControlProps) => ReactNode;
}

function FieldFrame({
  id,
  label,
  description,
  error,
  describedBy,
  invalid,
  children,
}: FieldFrameProps) {
  const generatedId = useId();
  const controlId = id ?? generatedId;
  const descriptionId = `${controlId}-description`;
  const errorId = `${controlId}-error`;
  const descriptions = [
    describedBy,
    description && descriptionId,
    error && errorId,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className="dd-field">
      <label className="dd-field-label" htmlFor={controlId}>
        {label}
      </label>
      {children({
        id: controlId,
        "aria-describedby": descriptions || undefined,
        "aria-invalid": error ? true : invalid,
      })}
      {description && (
        <p className="dd-field-description" id={descriptionId}>
          {description}
        </p>
      )}
      {error && (
        <p className="dd-field-error" id={errorId} role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

export interface TextFieldProps
  extends FieldProps, Omit<ComponentProps<"input">, "size"> {}

export function TextField({
  label,
  description,
  error,
  id,
  className = "",
  "aria-describedby": describedBy,
  "aria-invalid": invalid,
  ...props
}: TextFieldProps) {
  return (
    <FieldFrame
      id={id}
      label={label}
      description={description}
      error={error}
      describedBy={describedBy}
      invalid={invalid}
    >
      {(field) => (
        <input {...props} {...field} className={`dd-input ${className}`} />
      )}
    </FieldFrame>
  );
}

export interface TextAreaFieldProps
  extends FieldProps, ComponentProps<"textarea"> {}

export function TextAreaField({
  label,
  description,
  error,
  id,
  className = "",
  "aria-describedby": describedBy,
  "aria-invalid": invalid,
  ...props
}: TextAreaFieldProps) {
  return (
    <FieldFrame
      id={id}
      label={label}
      description={description}
      error={error}
      describedBy={describedBy}
      invalid={invalid}
    >
      {(field) => (
        <textarea
          rows={3}
          {...props}
          {...field}
          className={`dd-input dd-textarea ${className}`}
        />
      )}
    </FieldFrame>
  );
}

export interface SelectFieldProps
  extends FieldProps, Omit<ComponentProps<"select">, "size" | "multiple"> {}

export function SelectField({
  label,
  description,
  error,
  id,
  children,
  className = "",
  "aria-describedby": describedBy,
  "aria-invalid": invalid,
  ...props
}: SelectFieldProps) {
  return (
    <FieldFrame
      id={id}
      label={label}
      description={description}
      error={error}
      describedBy={describedBy}
      invalid={invalid}
    >
      {(field) => (
        <div className="dd-select-wrapper">
          <select
            {...props}
            {...field}
            className={`dd-input dd-select ${className}`}
          >
            {children}
          </select>
          <ChevronDown aria-hidden="true" />
        </div>
      )}
    </FieldFrame>
  );
}
