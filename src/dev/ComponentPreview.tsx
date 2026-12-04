import { useEffect, useRef, useState, type FormEvent } from "react";
import { ChevronDown, FolderOpen, Keyboard, RotateCcw } from "lucide-react";
import {
  Button,
  ConfirmationDialog,
  Dialog,
  DropdownMenu,
  EmptyState,
  IconButton,
  LoadingState,
  Message,
  SelectField,
  StatusIndicator,
  Tabs,
  TextAreaField,
  TextField,
  Tooltip,
} from "../components/ui";
import "./preview.css";

const palette = [
  "background",
  "surface",
  "surface-secondary",
  "foreground",
  "foreground-secondary",
  "border",
  "muted",
];

export default function ComponentPreview() {
  const [theme, setTheme] = useState(() => {
    const choice = new URLSearchParams(window.location.search).get("theme");
    return choice === "light" || choice === "dark" ? choice : "system";
  });
  const [tab, setTab] = useState(() =>
    new URLSearchParams(window.location.search).get("tab") === "feedback"
      ? "feedback"
      : "controls",
  );
  const [name, setName] = useState("");
  const [adapter, setAdapter] = useState("native_process");
  const [notes, setNotes] = useState("");
  const [nameError, setNameError] = useState<string>();
  const [notice, setNotice] = useState("");
  const [dialogOpen, setDialogOpen] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [busyDialogOpen, setBusyDialogOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const root = document.documentElement;
    if (theme === "system") delete root.dataset.theme;
    else root.dataset.theme = theme;
    return () => {
      delete root.dataset.theme;
    };
  }, [theme]);

  function resetFields() {
    setName("");
    setAdapter("native_process");
    setNotes("");
    setNameError(undefined);
    setNotice("Preview fields reset.");
  }

  function submitPreview(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!name.trim()) {
      setNameError("Enter a project name before saving the preview.");
      nameRef.current?.focus();
      return;
    }
    setNameError(undefined);
    setNotice(`Preview saved for ${name.trim()}.`);
  }

  const controls = (
    <div className="preview-sections">
      <section className="preview-section" aria-labelledby="preview-buttons">
        <h2 id="preview-buttons">Actions</h2>
        <p>Button variants, an accessible icon action, and disabled states.</p>
        <div className="preview-actions">
          <Button
            variant="primary"
            onClick={() => setNotice("Primary action selected.")}
          >
            Primary action
          </Button>
          <Button onClick={() => setNotice("Secondary action selected.")}>
            Secondary action
          </Button>
          <Button
            variant="ghost"
            onClick={() => setNotice("Quiet action selected.")}
          >
            Quiet action
          </Button>
          <Button disabled>Unavailable</Button>
          <Button loading>Saving example</Button>
          <Tooltip content="Move between controls with Tab and Shift+Tab.">
            <IconButton label="Keyboard help" icon={Keyboard} variant="ghost" />
          </Tooltip>
        </div>
      </section>

      <section className="preview-section" aria-labelledby="preview-fields">
        <h2 id="preview-fields">Form controls</h2>
        <p>Example values stay in this development preview.</p>
        <form className="preview-form" onSubmit={submitPreview} noValidate>
          <TextField
            ref={nameRef}
            label="Project name"
            description="Use a name you can recognize in the project list."
            value={name}
            error={nameError}
            required
            placeholder="Example project"
            onChange={(event) => {
              setName(event.currentTarget.value);
              setNameError(undefined);
            }}
          />
          <SelectField
            label="Adapter"
            value={adapter}
            onChange={(event) => setAdapter(event.currentTarget.value)}
          >
            <option value="native_process">Native process</option>
            <option value="ssh_tunnel">SSH tunnel</option>
          </SelectField>
          <TextField
            label="Example directory"
            value="C:\Projects\example-workspace"
            readOnly
            className="font-mono"
          />
          <TextField
            label="Disabled field"
            placeholder="Unavailable"
            disabled
          />
          <div className="preview-form-wide">
            <TextAreaField
              label="Notes"
              value={notes}
              onChange={(event) => setNotes(event.currentTarget.value)}
              placeholder="Optional preview notes"
            />
          </div>
          <div className="preview-actions preview-form-wide">
            <Button type="submit" variant="primary">
              Save preview
            </Button>
            <Button onClick={resetFields}>Clear fields</Button>
          </div>
        </form>
      </section>

      <section className="preview-section" aria-labelledby="preview-overlays">
        <h2 id="preview-overlays">Dialogs and menus</h2>
        <p>
          Focus stays inside a modal and returns to its trigger when it closes.
        </p>
        <div className="preview-actions">
          <Dialog
            open={dialogOpen}
            onOpenChange={setDialogOpen}
            trigger={<Button>Open dialog</Button>}
            title="Preview details"
            description="This dialog demonstrates the shared modal layout and focus behavior."
            actions={
              <Button variant="primary" onClick={() => setDialogOpen(false)}>
                Done
              </Button>
            }
          >
            <TextField label="Dialog note" placeholder="Enter a preview note" />
          </Dialog>
          <ConfirmationDialog
            open={confirmOpen}
            onOpenChange={setConfirmOpen}
            trigger={<Button variant="danger">Reset preview</Button>}
            title="Reset preview fields?"
            description="This clears only the example form on this page."
            confirmLabel="Reset fields"
            destructive
            onConfirm={() => {
              resetFields();
              setConfirmOpen(false);
            }}
          />
          <Dialog
            open={busyDialogOpen}
            onOpenChange={setBusyDialogOpen}
            trigger={<Button>Open busy state</Button>}
            title="Operation state example"
            description="Toggle the busy state to check that an active operation prevents accidental dismissal."
            busy={busy}
            actions={
              <Button onClick={() => setBusy((value) => !value)}>
                {busy ? "Finish example" : "Begin example"}
              </Button>
            }
          >
            {busy ? (
              <LoadingState label="Operation in progress" />
            ) : (
              <p>No operation is running in this preview.</p>
            )}
          </Dialog>
          <DropdownMenu
            label="Preview actions"
            trigger={
              <Button>
                More actions <ChevronDown aria-hidden="true" />
              </Button>
            }
            items={[
              {
                id: "fill",
                label: "Fill example",
                onSelect: () => {
                  setName("Example project");
                  setNameError(undefined);
                },
              },
              {
                id: "unavailable",
                label: "Unavailable action",
                disabled: true,
                onSelect: () => setNotice("Unavailable action selected."),
              },
              {
                id: "reset",
                label: "Reset fields",
                destructive: true,
                onSelect: resetFields,
              },
            ]}
          />
        </div>
      </section>
    </div>
  );

  const feedback = (
    <div className="preview-sections">
      <section className="preview-section" aria-labelledby="preview-status">
        <h2 id="preview-status">Status examples</h2>
        <p>
          Every status has a text label and an icon. Running and Ready remain
          distinct.
        </p>
        <div className="preview-actions">
          <StatusIndicator label="Stopped" />
          <StatusIndicator label="Starting" tone="information" />
          <StatusIndicator label="Running" tone="information" />
          <StatusIndicator label="Ready" tone="success" />
          <StatusIndicator label="Degraded" tone="warning" />
          <StatusIndicator label="Stopping" />
          <StatusIndicator label="Failed" tone="danger" />
          <StatusIndicator label="Unknown" />
        </div>
      </section>
      <section className="preview-section" aria-labelledby="preview-messages">
        <h2 id="preview-messages">Messages</h2>
        <div className="preview-message-list">
          <Message title="Preview saved" tone="success">
            The success message confirms a completed action.
          </Message>
          <Message title="Example warning" tone="warning">
            Warnings describe a condition that needs attention.
          </Message>
          <Message title="Example connection error" tone="danger">
            Check the connection and retry the operation.
          </Message>
          <Message title="Example information">
            Messages can include long paths such as{" "}
            <code>
              C:\Projects\an-example-workspace-with-a-long-name\services\api\configuration.yaml
            </code>
            .
          </Message>
        </div>
      </section>
      <section className="preview-section" aria-labelledby="preview-empty">
        <h2 id="preview-empty">Empty and loading states</h2>
        <EmptyState
          title="No preview items"
          description="Add an example to see how an empty state leads to an action."
          icon={FolderOpen}
          action={
            <Button onClick={() => setNotice("Example action selected.")}>
              Add example
            </Button>
          }
        />
        <LoadingState label="Loading example items…" />
      </section>
    </div>
  );

  return (
    <main className="preview-page">
      <header className="preview-header">
        <div>
          <h1>Interface foundations</h1>
          <p>
            DevDeck development preview. Component examples use local state.
          </p>
        </div>
        <div className="preview-theme">
          <SelectField
            label="Theme"
            value={theme}
            onChange={(event) => setTheme(event.currentTarget.value)}
          >
            <option value="system">System</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </SelectField>
        </div>
      </header>
      <section className="preview-palette" aria-label="Monochrome palette">
        {palette.map((token) => (
          <div key={token} className="preview-swatch">
            <span
              style={{ background: `var(--${token})` }}
              aria-hidden="true"
            />
            <code>{token}</code>
          </div>
        ))}
      </section>
      {notice && (
        <div className="preview-notice">
          <Message title={notice} tone="success" />
        </div>
      )}
      <Tabs
        label="Component groups"
        value={tab}
        onValueChange={setTab}
        items={[
          { value: "controls", label: "Controls", content: controls },
          { value: "feedback", label: "Feedback", content: feedback },
          {
            value: "unavailable",
            label: "Unavailable group",
            content: null,
            disabled: true,
          },
        ]}
      />
      <footer className="preview-footer">
        <RotateCcw aria-hidden="true" />
        <span>
          Switch themes and resize the window to inspect shared tokens.
        </span>
      </footer>
    </main>
  );
}
