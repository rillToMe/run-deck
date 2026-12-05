import { memo, type ReactNode } from "react";
import type { LogEntry } from "../../services/logs";
import { logTimestamp } from "./logPresentation";

export const LogEntryView = memo(function LogEntryView({
  entry,
}: {
  entry: LogEntry;
}) {
  const content: ReactNode[] = [];
  let cursor = 0;
  for (const range of entry.ansiStyles ?? []) {
    if (range.start > cursor)
      content.push(entry.content.slice(cursor, range.start));
    content.push(
      <span
        key={range.start}
        data-ansi-color={range.style.foreground ?? undefined}
        data-ansi-bold={range.style.bold || undefined}
        data-ansi-underline={range.style.underline || undefined}
      >
        {entry.content.slice(range.start, range.end)}
      </span>,
    );
    cursor = range.end;
  }
  content.push(entry.content.slice(cursor));
  return (
    <div className="log-entry" data-stream={entry.stream}>
      <div className="log-entry-meta">
        <time>{logTimestamp(entry.timestampUnixMs)}</time>
        <span className="log-stream">{entry.stream}</span>
        {entry.truncated && <span>truncated</span>}
      </div>
      <pre>{content}</pre>
    </div>
  );
});
