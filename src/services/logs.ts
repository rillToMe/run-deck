import { invokeRuntime, ProjectIpcError } from "./tauri";
import { subscribeEvent, type EventHandlers } from "./events";

export interface LogEntry {
  eventId: string;
  projectId: string;
  serviceId: string;
  timestampUnixMs: number;
  stream: "stdout" | "stderr";
  content: string;
  ansiSequencesRemoved: boolean;
  originalByteLength: number;
  storedByteLength: number;
  redacted: boolean;
  truncated: boolean;
  ansiStyles?: LogStyleRange[];
}

export interface LogStyleRange {
  start: number;
  end: number;
  style: { foreground: number | null; bold: boolean; underline: boolean };
}

export interface ServiceLogSnapshot {
  version: 1;
  revision: string;
  projectId: string;
  serviceId: string;
  entries: LogEntry[];
  limited: boolean;
  skippedEntries: number;
}

interface LogChangeEvent {
  version: 1;
  revision: string;
}

export async function getServiceLogs(
  projectId: string,
  serviceId: string,
): Promise<ServiceLogSnapshot> {
  const value: unknown = await invokeRuntime("get_service_logs", {
    projectId,
    serviceId,
  });
  return parseSnapshot(value, projectId, serviceId);
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function integer(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function byteLength(text: string): number {
  let bytes = 0;
  for (const character of text) {
    const code = character.codePointAt(0) ?? 0;
    bytes += code <= 0x7f ? 1 : code <= 0x7ff ? 2 : code <= 0xffff ? 3 : 4;
  }
  return bytes;
}

function stylesFor(content: string, value: unknown): LogStyleRange[] {
  if (!Array.isArray(value) || value.length > 128) return [];
  const styles: LogStyleRange[] = [];
  let end = 0;
  for (const range of value) {
    if (
      !record(range) ||
      !integer(range.start) ||
      !integer(range.end) ||
      range.start < end ||
      range.start >= range.end ||
      range.end > content.length ||
      !record(range.style)
    )
      return [];
    const { foreground, bold, underline } = range.style;
    if (
      (foreground !== null && (!integer(foreground) || foreground > 15)) ||
      typeof bold !== "boolean" ||
      typeof underline !== "boolean"
    )
      return [];
    for (const offset of [range.start, range.end]) {
      const code = content.charCodeAt(offset);
      if (code >= 0xdc00 && code <= 0xdfff) return [];
    }
    styles.push({
      start: range.start,
      end: range.end,
      style: { foreground, bold, underline },
    });
    end = range.end;
  }
  return styles;
}

function invalidResponse(): never {
  throw new ProjectIpcError(
    "log_read_failure",
    "The saved log response is invalid.",
  );
}

function parseSnapshot(
  value: unknown,
  projectId: string,
  serviceId: string,
): ServiceLogSnapshot {
  if (
    !record(value) ||
    value.version !== 1 ||
    value.projectId !== projectId ||
    value.serviceId !== serviceId ||
    typeof value.revision !== "string" ||
    !/^\d{1,20}$/.test(value.revision) ||
    !Array.isArray(value.entries) ||
    value.entries.length > 500 ||
    typeof value.limited !== "boolean" ||
    !integer(value.skippedEntries)
  )
    return invalidResponse();
  let bytes = 0;
  let styleCount = 0;
  const ids = new Set<string>();
  const entries: LogEntry[] = value.entries.map((entry: unknown) => {
    if (
      !record(entry) ||
      typeof entry.eventId !== "string" ||
      !/^[\x20-\x7e]{1,128}$/.test(entry.eventId) ||
      ids.has(entry.eventId) ||
      entry.projectId !== projectId ||
      entry.serviceId !== serviceId ||
      !integer(entry.timestampUnixMs) ||
      (entry.stream !== "stdout" && entry.stream !== "stderr") ||
      typeof entry.content !== "string" ||
      entry.content.length > 16 * 1024 ||
      /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/.test(
        entry.content,
      ) ||
      !integer(entry.originalByteLength) ||
      !integer(entry.storedByteLength) ||
      typeof entry.ansiSequencesRemoved !== "boolean" ||
      typeof entry.redacted !== "boolean" ||
      typeof entry.truncated !== "boolean"
    )
      return invalidResponse();
    const length = byteLength(entry.content);
    bytes += length;
    if (
      length > 16 * 1024 ||
      bytes > 512 * 1024 ||
      entry.content.split("\n").length > 257
    )
      return invalidResponse();
    ids.add(entry.eventId);
    let ansiStyles = stylesFor(entry.content, entry.ansiStyles);
    if (styleCount + ansiStyles.length > 1024) ansiStyles = [];
    styleCount += ansiStyles.length;
    return {
      eventId: entry.eventId,
      projectId,
      serviceId,
      timestampUnixMs: entry.timestampUnixMs,
      stream: entry.stream,
      content: entry.content,
      ansiSequencesRemoved: entry.ansiSequencesRemoved,
      originalByteLength: entry.originalByteLength,
      storedByteLength: entry.storedByteLength,
      redacted: entry.redacted,
      truncated: entry.truncated,
      ansiStyles,
    };
  });
  return {
    version: 1,
    revision: value.revision,
    projectId,
    serviceId,
    entries,
    limited: value.limited,
    skippedEntries: value.skippedEntries,
  };
}

export function sameLogEntry(first: LogEntry, second: LogEntry): boolean {
  const left = first.ansiStyles ?? [];
  const right = second.ansiStyles ?? [];
  return (
    first.eventId === second.eventId &&
    first.content === second.content &&
    first.stream === second.stream &&
    first.timestampUnixMs === second.timestampUnixMs &&
    first.truncated === second.truncated &&
    first.redacted === second.redacted &&
    first.ansiSequencesRemoved === second.ansiSequencesRemoved &&
    first.originalByteLength === second.originalByteLength &&
    first.storedByteLength === second.storedByteLength &&
    left.length === right.length &&
    left.every((range, index) => {
      const other = right[index];
      return (
        range.start === other.start &&
        range.end === other.end &&
        range.style.foreground === other.style.foreground &&
        range.style.bold === other.style.bold &&
        range.style.underline === other.style.underline
      );
    })
  );
}

export function subscribeLogChanges(
  handlers: EventHandlers<LogChangeEvent>,
): () => void {
  return subscribeEvent(
    "devdeck://logs-changed",
    (value): value is LogChangeEvent =>
      typeof value === "object" &&
      value !== null &&
      "version" in value &&
      value.version === 1 &&
      "revision" in value &&
      typeof value.revision === "string" &&
      /^\d+$/.test(value.revision),
    handlers,
    "Could not remove the log update listener.",
  );
}

export async function copyLogText(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}
