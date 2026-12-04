import type { ComponentProps } from "react";
import { LoaderCircle, type LucideIcon } from "lucide-react";

export interface ButtonProps extends ComponentProps<"button"> {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "default" | "small";
  loading?: boolean;
}

export function Button({
  variant = "secondary",
  size = "default",
  loading = false,
  disabled,
  type = "button",
  className = "",
  children,
  ...props
}: ButtonProps) {
  return (
    <button
      {...props}
      type={type}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      data-variant={variant}
      data-size={size}
      className={`dd-button ${className}`}
    >
      {loading && <LoaderCircle className="dd-spinner" aria-hidden="true" />}
      {children}
    </button>
  );
}

export interface IconButtonProps extends Omit<
  ButtonProps,
  "children" | "aria-label"
> {
  label: string;
  icon: LucideIcon;
}

export function IconButton({
  label,
  icon: Icon,
  className = "",
  loading,
  ...props
}: IconButtonProps) {
  return (
    <Button
      {...props}
      aria-label={label}
      loading={loading}
      className={`dd-icon-button ${className}`}
    >
      {!loading && <Icon aria-hidden="true" />}
    </Button>
  );
}
