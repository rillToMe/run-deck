import type {
  AdapterKind,
  HealthCheck,
  ProjectDraft,
  ReadinessPolicy,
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
  health: HealthFormValues;
  ports: PortField[];
  readinessPolicy: ReadinessPolicy;
}

export interface PortField {
  key: string;
  host: string;
  port: string;
}

export interface HealthFormValues {
  type: "none" | "process_alive" | "tcp" | "http";
  host: string;
  port: string;
  path: string;
  https: boolean;
  expectedStatus: string;
  intervalMs: string;
  timeoutMs: string;
  retries: string;
}

export const healthNumberFields = [
  { key: "intervalMs", label: "Check interval (ms)", min: 100, max: 3_600_000 },
  { key: "timeoutMs", label: "Check timeout (ms)", min: 10, max: 60_000 },
  { key: "retries", label: "Failure retries", min: 0, max: 10 },
] as const;

export type ServiceFormErrors = Record<string, string>;

export function sensitiveEnvironmentName(name: string): boolean {
  return /(?:^|_)(?:PASSWORD|PASSWD|TOKEN|SECRET|API_KEY|PRIVATE_KEY|CREDENTIALS?|AUTHORIZATION)(?:_|$)/i.test(
    name,
  );
}

export function serviceFormValues(service?: ServiceDraft): ServiceFormValues {
  const health = service?.healthCheck;
  const probe = health?.probe;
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
    readinessPolicy: service?.readinessPolicy ?? "not_checked",
    ports: (service?.ports ?? []).map((port) => ({
      key: crypto.randomUUID(),
      host: port.host,
      port: String(port.port),
    })),
    health: {
      type: probe?.type ?? "none",
      host: probe && "host" in probe ? probe.host : "127.0.0.1",
      port: probe && "port" in probe ? String(probe.port) : "8080",
      path: probe?.type === "http" ? probe.path : "/health",
      https: probe?.type === "http" ? probe.https : false,
      expectedStatus:
        probe?.type === "http" ? String(probe.expectedStatus) : "200",
      intervalMs: String(health?.intervalMs ?? 5000),
      timeoutMs: String(health?.timeoutMs ?? 1000),
      retries: String(health?.retries ?? 2),
    },
  };
}

export function validateServiceForm(
  values: ServiceFormValues,
): ServiceFormErrors {
  const errors: ServiceFormErrors = {};
  if (!values.name.trim()) errors.name = "Enter a service name.";
  if (!values.executable.trim())
    errors.executable = "Enter an executable path or name.";
  if (
    values.readinessPolicy === "health_check" &&
    values.health.type === "none"
  ) {
    errors.readinessPolicy =
      "Choose a health check or use another readiness policy.";
  }
  const declared = new Set<string>();
  for (const port of values.ports) {
    const validHost = port.host.includes(":")
      ? /^[0-9a-fA-F:.]+$/.test(port.host)
      : port.host.split(".").length === 4 &&
        port.host
          .split(".")
          .every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
    if (!validHost)
      errors[`port-host-${port.key}`] =
        "Enter an IPv4 or IPv6 address without brackets.";
    if (!integerInRange(port.port, 1, 65535))
      errors[`port-number-${port.key}`] = "Enter a port from 1 to 65535.";
    const address = `${port.host.toLowerCase()}/${Number(port.port)}`;
    if (declared.has(address))
      errors[`port-number-${port.key}`] = "Declare each TCP address only once.";
    declared.add(address);
  }
  const health = values.health;
  if (health.type !== "none") {
    for (const field of healthNumberFields) {
      if (!integerInRange(health[field.key], field.min, field.max)) {
        errors[`health-${field.key}`] =
          `Enter a whole number from ${field.min} to ${field.max}.`;
      }
    }
    if (health.type !== "process_alive") {
      if (!/^[A-Za-z0-9.:-]+$/.test(health.host)) {
        errors["health-host"] =
          "Enter a host name or IP address without a scheme, path, or credentials.";
      }
      if (!integerInRange(health.port, 1, 65535)) {
        errors["health-port"] = "Enter a port from 1 to 65535.";
      }
    }
    if (health.type === "http") {
      if (
        !health.path.startsWith("/") ||
        health.path.startsWith("//") ||
        health.path.length > 2048 ||
        /[\s\u0000-\u001f\u007f-\u009f?#\\]/u.test(health.path)
      ) {
        errors["health-path"] =
          "Enter a path starting with /, without a query, fragment, or spaces.";
      }
      if (!integerInRange(health.expectedStatus, 200, 599)) {
        errors["health-expectedStatus"] =
          "Enter an expected HTTP status from 200 to 599.";
      }
    }
  }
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
  const healthCheck = configuredHealthCheck(values.health);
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
    ...(healthCheck ? { healthCheck } : {}),
    ...(values.ports.length > 0
      ? {
          ports: values.ports.map(({ host, port }) => ({
            host,
            port: Number(port),
          })),
        }
      : {}),
    ...(values.readinessPolicy !== "not_checked"
      ? { readinessPolicy: values.readinessPolicy }
      : {}),
  };
}

function integerInRange(value: string, min: number, max: number): boolean {
  const number = Number(value);
  return (
    /^\d+$/.test(value) &&
    Number.isSafeInteger(number) &&
    number >= min &&
    number <= max
  );
}

function configuredHealthCheck(
  values: HealthFormValues,
): HealthCheck | undefined {
  if (values.type === "none") return undefined;
  return {
    probe:
      values.type === "process_alive"
        ? { type: "process_alive" }
        : values.type === "tcp"
          ? { type: "tcp", host: values.host, port: Number(values.port) }
          : {
              type: "http",
              host: values.host,
              port: Number(values.port),
              path: values.path,
              https: values.https,
              expectedStatus: Number(values.expectedStatus),
            },
    intervalMs: Number(values.intervalMs),
    timeoutMs: Number(values.timeoutMs),
    retries: Number(values.retries),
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
