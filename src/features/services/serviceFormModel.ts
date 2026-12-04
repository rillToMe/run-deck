import type {
  AdapterKind,
  ProjectDraft,
  ServiceDraft,
} from "../../services/tauri";

export interface ArgumentField {
  key: string;
  value: string;
}

export interface EnvironmentField {
  key: string;
  name: string;
  type: "literal" | "secret_ref";
  value: string;
}

export interface ServiceFormValues {
  id: string;
  name: string;
  adapter: AdapterKind;
  executable: string;
  arguments: ArgumentField[];
  workingDirectory: string;
  environment: EnvironmentField[];
  enabled: boolean;
  dependencies: string[];
}

export type ServiceFormErrors = Record<string, string>;

export function sensitiveEnvironmentName(name: string): boolean {
  return /(?:^|_)(?:PASSWORD|PASSWD|TOKEN|SECRET|API_KEY|PRIVATE_KEY|CREDENTIALS?|AUTHORIZATION)(?:_|$)/i.test(
    name,
  );
}

export function serviceFormValues(service?: ServiceDraft): ServiceFormValues {
  return {
    id: service?.id ?? crypto.randomUUID(),
    name: service?.name ?? "",
    adapter: service?.adapter ?? "native_process",
    executable: service?.command.executable ?? "",
    arguments:
      service?.command.arguments.map((value) => ({
        key: crypto.randomUUID(),
        value,
      })) ?? [],
    workingDirectory: service?.workingDirectory ?? "",
    environment: Object.entries(service?.environment ?? {}).map(
      ([name, value]) => ({ key: crypto.randomUUID(), name, ...value }),
    ),
    enabled: service?.enabled ?? true,
    dependencies: [...(service?.dependencies ?? [])],
  };
}

export function validateServiceForm(
  values: ServiceFormValues,
): ServiceFormErrors {
  const errors: ServiceFormErrors = {};
  if (!values.name.trim()) errors.name = "Enter a service name.";
  if (!values.executable.trim())
    errors.executable = "Enter an executable path or name.";
  const names = new Set<string>();
  for (const field of values.environment) {
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(field.name)) {
      errors[`name-${field.key}`] =
        "Use letters, digits, and underscores; start with a letter or underscore.";
    } else if (names.has(field.name.toUpperCase())) {
      errors[`name-${field.key}`] =
        "Each environment variable must have a unique name.";
    }
    names.add(field.name.toUpperCase());
    if (field.type === "secret_ref" && !field.value.trim()) {
      errors[`value-${field.key}`] = "Enter a secret reference.";
    }
    if (field.type === "literal" && sensitiveEnvironmentName(field.name)) {
      errors[`value-${field.key}`] =
        "Use a secret reference for this credential variable.";
    }
  }
  return errors;
}

export function serviceDraft(values: ServiceFormValues): ServiceDraft {
  return {
    id: values.id,
    name: values.name.trim(),
    adapter: values.adapter,
    command: {
      executable: values.executable,
      arguments: values.arguments.map((item) => item.value),
    },
    workingDirectory: values.workingDirectory.trim()
      ? values.workingDirectory
      : null,
    environment: Object.fromEntries(
      values.environment.map((field) => [
        field.name,
        { type: field.type, value: field.value },
      ]),
    ),
    enabled: values.enabled,
    dependencies: values.dependencies,
  };
}

export function withService(
  project: ProjectDraft,
  service: ServiceDraft,
): ProjectDraft {
  const exists = project.services.some((item) => item.id === service.id);
  return {
    ...project,
    services: exists
      ? project.services.map((item) =>
          item.id === service.id ? service : item,
        )
      : [...project.services, service],
  };
}

export const adapterLabels: Record<AdapterKind, string> = {
  native_process: "Native process",
  ssh_tunnel: "SSH tunnel",
  http_tunnel: "HTTP tunnel",
};
