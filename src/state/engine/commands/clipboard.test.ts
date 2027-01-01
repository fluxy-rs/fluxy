import type { Setter } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { AppSnapshot } from "../../../bindings";
import { makeClipboardReportInfo } from "../../../test/fixtures";
import type { ClipboardStore } from "../clipboard";

vi.mock("../../../api/engine", () => ({
  acceptClipboard: vi.fn(),
  clearClipboardReports: vi.fn(),
  clipboardReportsInfo: vi.fn(),
  openClipboardReports: vi.fn(),
  reportClipboardFalsePositive: vi.fn(),
  rejectClipboard: vi.fn(),
  setClipboardPolicy: vi.fn(),
  shareClipboard: vi.fn(),
}));

import { reportClipboardFalsePositive } from "../../../api/engine";
import { createClipboardCommands } from "./clipboard";

function createStore(): ClipboardStore {
  return {
    setSnapshot: vi.fn() as unknown as Setter<AppSnapshot | null>,
    snapshot: () => null,
    refresh: vi.fn(),
  };
}

function createCommands(onReportsChanged: () => void) {
  return createClipboardCommands({
    store: createStore(),
    refresh: vi.fn(async () => {}),
    onReportsChanged,
  });
}

describe("createClipboardCommands", () => {
  it("notifies the reports section once after a successful report", async () => {
    const info = makeClipboardReportInfo({ count: 1 });
    const onReportsChanged = vi.fn();
    vi.mocked(reportClipboardFalsePositive).mockResolvedValueOnce(info);

    const commands = createCommands(onReportsChanged);

    await expect(commands.reportClipboardFalsePositive("offer-1")).resolves.toBe(info);
    expect(reportClipboardFalsePositive).toHaveBeenCalledWith("offer-1");
    expect(onReportsChanged).toHaveBeenCalledTimes(1);
  });

  it("does not notify the reports section when the report rejects", async () => {
    const onReportsChanged = vi.fn();
    vi.mocked(reportClipboardFalsePositive).mockRejectedValueOnce(new Error("report failed"));

    const commands = createCommands(onReportsChanged);

    await expect(commands.reportClipboardFalsePositive("offer-1")).rejects.toThrow("report failed");
    expect(onReportsChanged).not.toHaveBeenCalled();
  });
});
