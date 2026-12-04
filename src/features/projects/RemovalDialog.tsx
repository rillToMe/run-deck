import { useRef, useState, type ReactElement, type RefObject } from "react";
import { ConfirmationDialog } from "../../components/ui";
import { projectErrorMessage } from "./projectErrors";

interface RemovalDialogProps {
  title: string;
  description: string;
  confirmLabel: string;
  trigger: ReactElement;
  onConfirm: () => Promise<void>;
  onRemoved?: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}

export function RemovalDialog({
  onConfirm,
  onRemoved,
  returnFocusRef,
  ...props
}: RemovalDialogProps) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const focusAfterRemoval = useRef<HTMLElement | null>(null);

  async function remove() {
    if (pending) return;
    setPending(true);
    setError(null);
    try {
      await onConfirm();
      focusAfterRemoval.current = returnFocusRef?.current ?? null;
      setOpen(false);
      onRemoved?.();
    } catch (failure: unknown) {
      setError(projectErrorMessage(failure));
    } finally {
      setPending(false);
    }
  }

  return (
    <ConfirmationDialog
      {...props}
      returnFocusRef={focusAfterRemoval}
      open={open}
      onOpenChange={(next) => {
        if (next) focusAfterRemoval.current = null;
        setError(null);
        setOpen(next);
      }}
      busy={pending}
      error={error}
      destructive
      onConfirm={() => {
        void remove();
      }}
    />
  );
}
