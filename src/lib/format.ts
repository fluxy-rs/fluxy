import type { AppEventEnvelope } from "../bindings";

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"] as const;

/** Human readable byte size using binary multiples (KiB shown as KB). */
export function formatBytes(bytes: number, fractionDigits = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), BYTE_UNITS.length - 1);
  const value = bytes / 1024 ** exponent;
  const digits = exponent === 0 ? 0 : value >= 100 ? 0 : value >= 10 ? 1 : fractionDigits;
  return `${value.toFixed(digits)} ${BYTE_UNITS[exponent]}`;
}

/** Transfer rate. Returns an em dash when the rate is unknown. */
export function formatSpeed(bytesPerSecond: number): string {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond <= 0) {
    return "—";
  }
  return `${formatBytes(bytesPerSecond)}/s`;
}

/** Whole percent, clamped to 0..100. */
export function formatPercent(done: number, total: number): number {
  if (!Number.isFinite(total) || total <= 0) {
    return 0;
  }
  return Math.max(0, Math.min(100, Math.round((done / total) * 100)));
}

/** Seconds left at the current rate, or null when it cannot be estimated. */
export function etaSeconds(done: number, total: number, bytesPerSecond: number): number | null {
  if (
    !Number.isFinite(bytesPerSecond) ||
    bytesPerSecond <= 0 ||
    !Number.isFinite(total) ||
    total <= 0
  ) {
    return null;
  }
  return Math.max(0, total - done) / bytesPerSecond;
}

export function formatEta(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds <= 0) {
    return "—";
  }
  if (seconds < 60) {
    return `${Math.ceil(seconds)}s`;
  }
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    return `${minutes}m ${Math.round(seconds % 60)}s`;
  }
  const hours = Math.floor(minutes / 60);
  return `${hours}h ${minutes % 60}m`;
}

export function shortId(id: string, length = 12): string {
  return id.length > length ? `${id.slice(0, length)}…` : id;
}

export function eventName(envelope: AppEventEnvelope): string {
  const event = envelope.event;
  if (event.category === "error") {
    return `error.${event.error.code}`;
  }
  return `${event.category}.${event.data.type}`;
}

export function formatTime(ms: number, locale: string): string {
  return new Date(ms).toLocaleTimeString(locale, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function formatClock(ms: number, locale: string): string {
  return new Date(ms).toLocaleTimeString(locale, {
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatDate(ms: number, locale: string): string {
  return new Date(ms).toLocaleDateString(locale, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // WebView clipboard permissions vary; fall back to a hidden selection.
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "true");
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      const copied = document.execCommand("copy");
      area.remove();
      return copied;
    } catch {
      return false;
    }
  }
}

/// Where a path starts: a drive, a UNC share, or any rooted directory.
const PATH_START = /(?:[A-Za-z]:\\|\\\\|\/(?:[A-Za-z0-9._-]+)\/)/;

/**
 * One log line, safe to paste.
 *
 * The path is replaced from its start to the end of the line rather than to
 * the first space: a Windows profile name can contain one, and a redaction that
 * leaves `Doe\\AppData\\...` behind is worse than losing the rest of the message.
 * The debug level is where most paths live, and the settings page recommends
 * turning it on when reporting a problem, so the tail cannot be copied as-is
 * while the panel promises full paths are redacted.
 */
export function redactLogLine(line: string): string {
  const start = line.search(PATH_START);
  return start === -1 ? line : `${line.slice(0, start)}<path>`;
}

/** The RFC3339 UTC prefix tracing writes at the start of every line. */
const LOG_TIMESTAMP = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z)/;

/**
 * Show the log timestamp in the reader's local clock. The file itself stays
 * UTC for support; a user comparing 03:03Z with their 11:03 clock cannot. A
 * line without the standard prefix is returned untouched.
 */
export function localizeLogTimestamp(line: string): string {
  const match = LOG_TIMESTAMP.exec(line);
  if (!match) return line;
  const date = new Date(match[1]);
  if (Number.isNaN(date.getTime())) return line;
  const pad = (value: number) => String(value).padStart(2, "0");
  const local = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  return `${local}${line.slice(match[0].length)}`;
}

export function redactLogs(lines: string[]): string[] {
  return lines.filter((line) => !/\b(TRACE|DEBUG)\b/.test(line)).map(redactLogLine);
}

/**
 * The bug-report payload: the caller's readings, plus the recent log tail.
 *
 * The tail is optional because a caller may not be able to read it (the engine
 * is what serves it, and the error screen can be showing because the engine is
 * unreachable), but when present it is the part a maintainer reads first. It
 * is redacted here, not by the caller, so no caller can forget.
 */
export function errorDetails(details: unknown, logs: string[] = []): string {
  const safe = redactLogs(logs);
  const payload =
    safe.length > 0 && typeof details === "object" && details !== null
      ? { ...(details as Record<string, unknown>), log_tail: safe }
      : details;
  try {
    return JSON.stringify(payload, null, 2);
  } catch {
    return String(payload);
  }
}
