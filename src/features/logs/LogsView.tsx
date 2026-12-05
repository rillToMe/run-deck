import { useEffect, useRef, useState } from "react";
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
import { logText, logTimestamp, visibleLogs } from "./logPresentation";
import "./logs.css";

export function LogsView({
  project,
  selectedId,
  onSelect,
}: {
  project: ProjectDraft;
  selectedId: string | null;
  onSelect: (id: string) => void;
}) {
  const service =
    project.services.find((service) => service.id === selectedId) ??
    project.services[0];
  if (!service)
    return (
      <EmptyState
        icon={TerminalSquare}
        title="No service logs yet"
        description="Add a service to this project, then run it to capture stdout and stderr."
      />
    );
  return (
    <section className="logs-view" aria-label="Service logs">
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
      <ServiceLogs
        key={`${project.id}:${service.id}`}
        projectId={project.id}
        service={service}
      />
    </section>
  );
}

function ServiceLogs({
  projectId,
  service,
}: {
  projectId: string;
  service: ServiceDraft;
}) {
  const logs = useServiceLogs(projectId, service.id);
  const [stream, setStream] = useState("all");
  const [search, setSearch] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [wrap, setWrap] = useState(true);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [copyState, setCopyState] = useState<
    "idle" | "pending" | "done" | "error"
  >("idle");
  const consoleRef = useRef<HTMLDivElement>(null);
  const copyRevision = useRef(0);
  const entries = logs.snapshot?.entries ?? [];
  const visible = visibleLogs(entries, stream, search, hidden);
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
    <>
      <div className="logs-filters">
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
            onClick={() =>
              setHidden(new Set(entries.map((entry) => entry.eventId)))
            }
          >
            Clear view
          </Button>
          <Button size="small" disabled={logs.loading} onClick={logs.refresh}>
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
        role="region"
        aria-label={`${service.name} log output`}
        tabIndex={0}
        aria-busy={logs.loading && !logs.snapshot}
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
          <div
            className="log-entry"
            key={entry.eventId}
            data-stream={entry.stream}
          >
            <div className="log-entry-meta">
              <time>{logTimestamp(entry.timestampUnixMs)}</time>
              <span className="log-stream">{entry.stream}</span>
              {entry.truncated && <span>truncated</span>}
            </div>
            <pre>{entry.content}</pre>
          </div>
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
    </>
  );
}
