import type { LogEntry } from "../../services/logs";

export function logTimestamp(timestamp: number): string {
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime())
    ? "Timestamp unavailable"
    : date.toISOString();
}

export function visibleLogs(
  entries: readonly LogEntry[],
  stream: string,
  search: string,
  hidden: ReadonlySet<string>,
): LogEntry[] {
  const query = search.toLocaleLowerCase();
  return entries.filter(
    (entry) =>
      !hidden.has(entry.eventId) &&
      (stream === "all" || entry.stream === stream) &&
      entry.content.toLocaleLowerCase().includes(query),
  );
}

export function logText(entries: readonly LogEntry[]): string {
  return entries
    .map(
      (entry) =>
        `${logTimestamp(entry.timestampUnixMs)} [${entry.stream}] ${entry.content}${entry.content.endsWith("\n") ? "" : "\n"}`,
    )
    .join("");
}
