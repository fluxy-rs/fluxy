import { describe, expect, it } from "vitest";
import {
  errorDetails,
  etaSeconds,
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
  localizeLogTimestamp,
  redactLogLine,
  redactLogs,
} from "./format";

describe("formatBytes", () => {
  it("scales to binary multiples", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-1)).toBe("0 B");
    expect(formatBytes(999)).toBe("999 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1024 * 1024)).toBe("1.0 MB");
  });

  it("drops the fraction once the mantissa is wide", () => {
    expect(formatBytes(10 * 1024 * 1024)).toBe("10.0 MB");
    expect(formatBytes(150 * 1024 * 1024)).toBe("150 MB");
    expect(formatBytes(2 * 1024 ** 4)).toBe("2.0 TB");
  });
});

describe("formatSpeed", () => {
  it("appends the rate unit and hides unknown rates", () => {
    expect(formatSpeed(0)).toBe("—");
    expect(formatSpeed(-5)).toBe("—");
    expect(formatSpeed(1024)).toBe("1.0 KB/s");
    expect(formatSpeed(2 * 1024 * 1024)).toBe("2.0 MB/s");
  });
});

describe("formatPercent", () => {
  it("rounds and clamps to the 0..100 range", () => {
    expect(formatPercent(0, 0)).toBe(0);
    expect(formatPercent(0, 2048)).toBe(0);
    expect(formatPercent(512, 2048)).toBe(25);
    expect(formatPercent(2048, 2048)).toBe(100);
    expect(formatPercent(4096, 2048)).toBe(100);
  });
});

describe("etaSeconds and formatEta", () => {
  it("needs a positive rate and a known total", () => {
    expect(etaSeconds(0, 1024, 0)).toBeNull();
    expect(etaSeconds(0, 0, 1024)).toBeNull();
    expect(etaSeconds(512, 2048, 512)).toBe(3);
    expect(etaSeconds(2048, 2048, 512)).toBe(0);
  });

  it("formats seconds, minutes, and hours", () => {
    expect(formatEta(null)).toBe("—");
    expect(formatEta(0)).toBe("—");
    expect(formatEta(2)).toBe("2s");
    expect(formatEta(59.2)).toBe("60s");
    expect(formatEta(65)).toBe("1m 5s");
    expect(formatEta(3700)).toBe("1h 1m");
  });
});

describe("errorDetails", () => {
  it("adds the log tail when one is available", () => {
    const payload = JSON.parse(errorDetails({ version: "1.0.0" }, ["line one", "line two"]));
    expect(payload.version).toBe("1.0.0");
    expect(payload.log_tail).toEqual(["line one", "line two"]);
  });

  it("leaves the payload alone without logs", () => {
    const payload = JSON.parse(errorDetails({ version: "1.0.0" }));
    expect(payload.log_tail).toBeUndefined();
  });

  it("keeps a non-object payload readable", () => {
    expect(errorDetails("plain text", ["line"])).toContain("plain text");
  });
});

describe("redactLogs", () => {
  it("drops debug lines", () => {
    const lines = [
      "2026-12-23T10:00:00Z  INFO fluxy: started",
      "2026-12-23T10:00:01Z DEBUG fluxy: step",
    ];
    expect(redactLogs(lines)).toEqual(["2026-12-23T10:00:00Z  INFO fluxy: started"]);
  });

  it("replaces a path from its start to the end of the line", () => {
    expect(redactLogLine("saved to C:\\Users\\me\\Documents\\report.bin")).toBe("saved to <path>");
    // A profile name with a space must not leave its tail behind.
    expect(redactLogLine("log_dir=C:\\Users\\John Doe\\AppData\\fluxy started")).toBe(
      "log_dir=<path>",
    );
    expect(redactLogLine("saved to /home/me/Documents/report.bin")).toBe("saved to <path>");
    expect(redactLogLine("mounted /Volumes/Backup/disk")).toBe("mounted <path>");
    expect(redactLogLine("share \\\\nas\\media\\film.mkv")).toBe("share <path>");
  });

  it("leaves an ordinary line alone", () => {
    expect(redactLogLine("2026 INFO fluxy: transfer finished")).toBe(
      "2026 INFO fluxy: transfer finished",
    );
  });
});

describe("localizeLogTimestamp", () => {
  it("shows the tracing UTC prefix in the local clock without touching the message", () => {
    const line = "2026-01-01T00:00:00.123Z  INFO fluxy: started";
    const local = new Date("2026-01-01T00:00:00Z");
    const pad = (value: number) => String(value).padStart(2, "0");
    const stamp = `${local.getFullYear()}-${pad(local.getMonth() + 1)}-${pad(local.getDate())} ${pad(local.getHours())}:${pad(local.getMinutes())}:${pad(local.getSeconds())}`;
    const rendered = localizeLogTimestamp(line);
    expect(rendered).toBe(`${stamp}  INFO fluxy: started`);
    expect(rendered).not.toContain("2026-01-01T00:00:00.123Z");
  });

  it("leaves lines without a tracing prefix untouched", () => {
    expect(localizeLogTimestamp("plain line")).toBe("plain line");
    expect(localizeLogTimestamp("2026 INFO fluxy: old")).toBe("2026 INFO fluxy: old");
  });
});
