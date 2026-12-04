import {
  useRef,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { Button, IconButton } from "./Button";
import { Message } from "./Feedback";

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  trigger: ReactElement;
  title: string;
  description: string;
  children?: ReactNode;
  actions?: ReactNode;
  busy?: boolean;
  initialFocusRef?: RefObject<HTMLElement | null>;
  returnFocusRef?: RefObject<HTMLElement | null>;
  size?: "default" | "wide";
}

export function Dialog({
  open,
  onOpenChange,
  trigger,
  title,
  description,
  children,
  actions,
  busy = false,
  initialFocusRef,
  returnFocusRef,
  size = "default",
}: DialogProps) {
  return (
    <DialogPrimitive.Root
      open={open}
      onOpenChange={(next) => {
        if (!busy || next) onOpenChange(next);
      }}
    >
      <DialogPrimitive.Trigger asChild>{trigger}</DialogPrimitive.Trigger>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="dd-dialog-overlay" />
        <DialogPrimitive.Content
          className="dd-dialog"
          data-size={size}
          aria-busy={busy || undefined}
          onOpenAutoFocus={(event) => {
            if (initialFocusRef?.current) {
              event.preventDefault();
              initialFocusRef.current.focus();
            }
          }}
          onCloseAutoFocus={(event) => {
            if (returnFocusRef?.current) {
              event.preventDefault();
              returnFocusRef.current.focus();
            }
          }}
          onEscapeKeyDown={(event) => {
            if (busy) event.preventDefault();
          }}
          onPointerDownOutside={(event) => {
            if (busy) event.preventDefault();
          }}
        >
          <div className="dd-dialog-header">
            <DialogPrimitive.Title className="dd-dialog-title">
              {title}
            </DialogPrimitive.Title>
            <DialogPrimitive.Close asChild>
              <IconButton
                label="Close dialog"
                icon={X}
                variant="ghost"
                size="small"
                disabled={busy}
              />
            </DialogPrimitive.Close>
          </div>
          <DialogPrimitive.Description className="dd-dialog-description">
            {description}
          </DialogPrimitive.Description>
          {children && <div className="dd-dialog-body">{children}</div>}
          {actions && <div className="dd-dialog-actions">{actions}</div>}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

export interface ConfirmationDialogProps extends Omit<
  DialogProps,
  "children" | "actions" | "initialFocusRef"
> {
  confirmLabel: string;
  onConfirm: () => void;
  cancelLabel?: string;
  destructive?: boolean;
  error?: string | null;
}

export function ConfirmationDialog({
  confirmLabel,
  onConfirm,
  cancelLabel = "Cancel",
  destructive = false,
  busy = false,
  onOpenChange,
  error,
  ...props
}: ConfirmationDialogProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  return (
    <Dialog
      {...props}
      busy={busy}
      onOpenChange={onOpenChange}
      initialFocusRef={cancelRef}
      children={
        error ? (
          <Message title="Action failed" tone="danger">
            {error}
          </Message>
        ) : undefined
      }
      actions={
        <>
          <Button
            ref={cancelRef}
            disabled={busy}
            onClick={() => onOpenChange(false)}
          >
            {cancelLabel}
          </Button>
          <Button
            variant={destructive ? "danger" : "primary"}
            loading={busy}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
        </>
      }
    />
  );
}
