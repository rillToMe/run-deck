import type { ReactNode } from "react";
import {
  Circle,
  CircleCheck,
  CircleX,
  Info,
  LoaderCircle,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";

export type Tone = "neutral" | "success" | "warning" | "danger" | "information";

const toneIcons: Record<Tone, LucideIcon> = {
  neutral: Circle,
  success: CircleCheck,
  warning: TriangleAlert,
  danger: CircleX,
  information: Info,
};

export interface StatusIndicatorProps {
  label: string;
  tone?: Tone;
}

export function StatusIndicator({
  label,
  tone = "neutral",
}: StatusIndicatorProps) {
  const Icon = toneIcons[tone];
  return (
    <span className="dd-status" data-tone={tone}>
      <Icon className="dd-tone-icon" aria-hidden="true" />
      <span>{label}</span>
    </span>
  );
}

export interface MessageProps {
  title: string;
  children?: ReactNode;
  tone?: Tone;
}

export function Message({
  title,
  children,
  tone = "information",
}: MessageProps) {
  const Icon = toneIcons[tone];
  return (
    <div
      className="dd-message"
      data-tone={tone}
      role={tone === "danger" ? "alert" : "status"}
    >
      <Icon className="dd-tone-icon" aria-hidden="true" />
      <div className="dd-message-content">
        <p className="dd-message-title">{title}</p>
        {children && <div className="dd-message-description">{children}</div>}
      </div>
    </div>
  );
}

export interface EmptyStateProps {
  title: string;
  description: string;
  icon?: LucideIcon;
  action?: ReactNode;
}

export function EmptyState({
  title,
  description,
  icon: Icon,
  action,
}: EmptyStateProps) {
  return (
    <div className="dd-empty-state">
      {Icon && <Icon aria-hidden="true" />}
      <h3>{title}</h3>
      <p>{description}</p>
      {action && <div>{action}</div>}
    </div>
  );
}

export function LoadingState({ label = "Loading…" }: { label?: string }) {
  return (
    <div className="dd-loading-state" role="status">
      <LoaderCircle className="dd-spinner" aria-hidden="true" />
      <span>{label}</span>
    </div>
  );
}
