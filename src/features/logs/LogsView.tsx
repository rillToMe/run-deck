import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Copy, RefreshCw, TerminalSquare } from "lucide-react";
import {
  Button,
  EmptyState,
  LoadingState,
  Message,
  SelectField,
  TextField,
} from "../../components/ui";
import type { ProjectDraft, ServiceDraft } from "../../services/tauri";
import { copyLogText } from "../../services/logs";
import { useServiceLogs } from "./useServiceLogs";
import { logText, visibleLogs } from "./logPresentation";
import { LogEntryView } from "./LogEntryView";
import "./logs.css";

export function LogsView({
  project,
  selectedId,
  onSelect,
  returnFocusRef,
}: {
  project: ProjectDraft;
  selectedId: string | null;
  onSelect: (id: string) => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}) {
  const focused = useRef(false);
  const service =
    project.services.find((service) => service.id === selectedId) ??
    project.services[0];
  useLayoutEffect(() => {
    return () => {
      if (focused.current)
        returnFocusRef.current?.focus({ preventScroll: true });
    };
  }, [project.id, Boolean(service), returnFocusRef]);
  if (!service)
    return (
      <EmptyState
        icon={TerminalSquare}
        title="No service logs yet"
        description="Add a service to this project, then run it to capture stdout and stderr."
      />
    );
  return (
    <section
      className="logs-view"
      aria-label="Service logs"
      onFocusCapture={() => {
        focused.current = true;
      }}
      onBlurCapture={(event) => {
        if (
          event.relatedTarget instanceof Node &&
          !event.currentTarget.contains(event.relatedTarget)
        )
          focused.current = false;
      }}
    >
      <ServiceLogs
        key={project.id}
        project={project}
        service={service}
        onSelect={onSelect}
      />
    </section>
  );
}

function ServiceLogs({
  project,
  service,
  onSelect,
}: {
  project: ProjectDraft;
  service: ServiceDraft;
  onSelect: (id: string) => void;
}) {
  const logs = useServiceLogs(project.id, service.id);
  const [stream, setStream] = useState("all");
  const [search, setSearch] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [wrap, setWrap] = useState(true);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [copyState, setCopyState] = useState<
    "idle" | "pending" | "done" | "error"
  >("idle");
  const consoleRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const copyRevision = useRef(0);
  const entries = logs.snapshot?.entries ?? [];
  const visible = useMemo(
    () => visibleLogs(entries, stream, search, hidden),
    [entries, stream, search, hidden],
  );
  const lastId = visible[visible.length - 1]?.eventId;
  useEffect(() => {
    if (autoScroll && consoleRef.current)
      consoleRef.current.scrollTop = consoleRef.current.scrollHeight;
  }, [autoScroll, lastId, stream, search, hidden, wrap]);
  useEffect(() => {
    setCopyState("idle");
    copyRevision.current += 1;
    return () => {
      copyRevision.current += 1;
    };
  }, [stream, search, hidden, lastId]);
  useEffect(() => {
    setStream("all");
    setSearch("");
    setHidden(new Set());
    setAutoScroll(true);
    setCopyState("idle");
    copyRevision.current += 1;
  }, [service.id]);
  useEffect(() => {
    function selectionChanged() {
      const selection = window.getSelection();
      if (
        selection &&
        !selection.isCollapsed &&
        consoleRef.current?.contains(selection.anchorNode)
      )
        setAutoScroll(false);
    }
    document.addEventListener("selectionchange", selectionChanged);
    return () =>
      document.removeEventListener("selectionchange", selectionChanged);
  }, []);

  async function copy() {
    const revision = copyRevision.current;
    setCopyState("pending");
    try {
      await copyLogText(logText(visible));
      if (revision === copyRevision.current) setCopyState("done");
    } catch {
      if (revision === copyRevision.current) setCopyState("error");
    }
  }

  return (
    <div
      className="log-session"
      onKeyDown={(event) => {
        if (
          (event.ctrlKey || event.metaKey) &&
          !event.altKey &&
          event.key.toLowerCase() === "f"
        ) {
          event.preventDefault();
          searchRef.current?.focus();
        } else if (
          event.key === "Escape" &&
          event.target === searchRef.current
        ) {
          event.preventDefault();
          setSearch("");
          consoleRef.current?.focus({ preventScroll: true });
        }
      }}
    >
      <div className="logs-filters">
        <SelectField
          label="Log service"
          value={service.id}
          onChange={(event) => onSelect(event.currentTarget.value)}
        >
          {project.services.map((service) => (
            <option key={service.id} value={service.id}>
              {service.name}
            </option>
          ))}
        </SelectField>
        <SelectField
          label="Log stream"
          value={stream}
          onChange={(event) => setStream(event.currentTarget.value)}
        >
          <option value="all">All streams</option>
          <option value="stdout">stdout</option>
          <option value="stderr">stderr</option>
        </SelectField>
        <TextField
          ref={searchRef}
          aria-keyshortcuts="Control+f Meta+f"
          label="Search logs"
          type="search"
          value={search}
          maxLength={256}
          placeholder="Filter loaded output"
          onChange={(event) => setSearch(event.currentTarget.value)}
        />
      </div>
      <div className="logs-actions">
        <div className="workspace-actions">
          <Button
            size="small"
            aria-pressed={autoScroll}
            onClick={() => setAutoScroll((value) => !value)}
          >
            Auto-scroll
          </Button>
          <Button
            size="small"
            aria-pressed={wrap}
            onClick={() => setWrap((value) => !value)}
          >
            Wrap lines
          </Button>
        </div>
        <div className="workspace-actions">
          <Button
            size="small"
            disabled={visible.length === 0 || copyState === "pending"}
            onClick={() => {
              void copy();
            }}
          >
            <Copy aria-hidden="true" />
            Copy visible
          </Button>
          <Button
            size="small"
            disabled={entries.length === 0}
            onClick={() => {
              setHidden(new Set(entries.map((entry) => entry.eventId)));
              consoleRef.current?.focus({ preventScroll: true });
            }}
          >
            Clear view
          </Button>
          <Button
            size="small"
            aria-disabled={logs.loading}
            onClick={() => {
              if (!logs.loading) logs.refresh();
            }}
          >
            <RefreshCw aria-hidden="true" />
            Refresh logs
          </Button>
        </div>
      </div>
      {logs.error && (
        <Message title="Could not load service logs" tone="danger">
          {logs.error}
          {logs.snapshot && " Showing the last loaded output."}
        </Message>
      )}
      {logs.eventError && (
        <div className="workspace-error">
          <Message title="Live log updates unavailable" tone="warning">
            Refresh logs manually or reconnect updates.
          </Message>
          <Button size="small" onClick={logs.reconnect}>
            Reconnect log updates
          </Button>
        </div>
      )}
      {logs.loading && !logs.snapshot && (
        <LoadingState label="Loading service logs…" />
      )}
      <div className="logs-summary workspace-help">
        <span>
          {visible.length} of {entries.length} loaded entries ·{" "}
          {autoScroll ? "Following latest output" : "Auto-scroll paused"}
        </span>
        <span role="status">
          {copyState === "done"
            ? "Visible logs copied."
            : copyState === "error"
              ? "Clipboard unavailable. Select log text and copy with your keyboard."
              : ""}
        </span>
      </div>
      <div
        ref={consoleRef}
        className="log-console"
        data-wrap={wrap}
        data-follow={autoScroll}
        role="region"
        aria-label={`${service.name} log output`}
        tabIndex={0}
        aria-busy={logs.loading && !logs.snapshot}
        onKeyDown={(event) => {
          const element = event.currentTarget;
          const scrolling = [
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "ArrowUp",
            "ArrowDown",
          ].includes(event.key);
          if (!scrolling || event.shiftKey || event.altKey) return;
          event.preventDefault();
          setAutoScroll(
            (event.ctrlKey || event.metaKey) && event.key === "End",
          );
          if (event.key === "Home") element.scrollTop = 0;
          else if (event.key === "End")
            element.scrollTop = element.scrollHeight;
          else
            element.scrollTop +=
              (event.key === "ArrowUp" || event.key === "PageUp" ? -1 : 1) *
              (event.key.startsWith("Page") ? element.clientHeight : 24);
        }}
        onScroll={(event) => {
          const element = event.currentTarget;
          if (
            autoScroll &&
            element.scrollHeight - element.clientHeight - element.scrollTop > 2
          )
            setAutoScroll(false);
        }}
      >
        {visible.map((entry) => (
          <LogEntryView key={entry.eventId} entry={entry} />
        ))}
        {visible.length === 0 && (
          <p className="log-empty">
            {!logs.snapshot
              ? logs.error
                ? "Logs are unavailable. Refresh logs to retry."
                : "Waiting for saved output…"
              : entries.length === 0
                ? "No saved output for this service. Run it to capture logs."
                : hidden.size > 0 && !search && stream === "all"
                  ? "View cleared. New output will appear here."
                  : "No loaded entries match these filters."}
          </p>
        )}
      </div>
      <p className="workspace-help">
        Read-only output. Select text to copy an excerpt. Clear view keeps saved
        logs.
      </p>
      <p className="workspace-help">
        Ctrl/Cmd+F searches loaded output. Escape returns to output.
        Ctrl/Cmd+End follows latest output.
      </p>
      {logs.snapshot?.limited && (
        <p className="workspace-help">
          Showing recent output only, up to 500 entries and 512 KiB. Search and
          copy apply to loaded entries.
        </p>
      )}
      {Boolean(logs.snapshot?.skippedEntries) && (
        <Message
          title="Some saved entries could not be displayed"
          tone="warning"
        >
          {logs.snapshot?.skippedEntries} invalid entries were skipped.
        </Message>
      )}
    </div>
  );
}
