import { createSignal, flush, type Setter } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { AppSnapshot } from "../../../bindings";
import { makeClipboardReportInfo, makeShare, makeSnapshot } from "../../../test/fixtures";
import type { ClipboardStore } from "../clipboard";

vi.mock("../../../api/engine", () => ({
  acceptClipboard: vi.fn(),
  clearClipboardReports: vi.fn(),
  clipboardReportsInfo: vi.fn(),
  markClipboardCurrent: vi.fn(),
  markClipboardShare: vi.fn(),
  openClipboardReports: vi.fn(),
  reportClipboardFalsePositive: vi.fn(),
  rejectClipboard: vi.fn(),
  setClipboardPolicy: vi.fn(),
  shareClipboard: vi.fn(),
}));

import {
  markClipboardCurrent,
  markClipboardShare,
  reportClipboardFalsePositive,
} from "../../../api/engine";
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

  it("passes the mark through to the current-clipboard command", async () => {
    vi.mocked(markClipboardCurrent).mockResolvedValueOnce(undefined);
    const commands = createCommands(vi.fn());

    await expect(commands.markClipboardCurrent("sensitive")).resolves.toBeUndefined();
    expect(markClipboardCurrent).toHaveBeenCalledWith("sensitive");
  });

  it("upserts and returns the share returned by a manual mark", async () => {
    const existing = makeShare({
      offer_id: "offer-marked",
      direction: "sent",
      state: "applied",
      preview: "raw text",
      sensitivity: "normal",
      sensitivity_kinds: [],
    });
    const [snapshot, setSnapshot] = createSignal<AppSnapshot | null>(
      makeSnapshot({ clipboard: { shares: [existing] } }),
    );
    const updated = makeShare({
      ...existing,
      preview: "•••••",
      raw_preview: "raw text",
      sensitivity: "secret",
      sensitivity_kinds: ["custom"],
    });
    vi.mocked(markClipboardShare).mockResolvedValueOnce(updated);
    const commands = createClipboardCommands({
      store: { setSnapshot, snapshot, refresh: vi.fn() },
      refresh: vi.fn(async () => {}),
    });

    await expect(commands.markClipboardShare("offer-marked", "sensitive")).resolves.toBe(updated);
    flush();

    expect(markClipboardShare).toHaveBeenCalledWith("offer-marked", "sensitive");
    expect(snapshot()?.clipboard.shares[0]).toMatchObject({
      offer_id: "offer-marked",
      preview: "•••••",
      raw_preview: "raw text",
      sensitivity: "secret",
      sensitivity_kinds: ["custom"],
    });
  });
});
