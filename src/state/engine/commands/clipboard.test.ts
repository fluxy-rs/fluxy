import { createSignal, flush, type Setter } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { AppSnapshot } from "../../../bindings";
import {
  makeClipboardReportInfo,
  makeClipboardRule,
  makeSettings,
  makeShare,
  makeSnapshot,
} from "../../../test/fixtures";
import type { ClipboardStore } from "../clipboard";

vi.mock("../../../api/engine", () => ({
  acceptClipboard: vi.fn(),
  clearClipboardReports: vi.fn(),
  clipboardReportsInfo: vi.fn(),
  clipboardRulesCopy: vi.fn(),
  clipboardRulesExport: vi.fn(),
  clipboardRulesImport: vi.fn(),
  clipboardRulesList: vi.fn(),
  clipboardRulesSave: vi.fn(),
  markClipboardCurrent: vi.fn(),
  markClipboardShare: vi.fn(),
  openClipboardReports: vi.fn(),
  reportClipboardFalsePositive: vi.fn(),
  rejectClipboard: vi.fn(),
  setClipboardHighEntropyDetection: vi.fn(),
  setClipboardPolicy: vi.fn(),
  shareClipboard: vi.fn(),
}));

import {
  clipboardRulesCopy,
  clipboardRulesExport,
  clipboardRulesImport,
  clipboardRulesList,
  clipboardRulesSave,
  markClipboardCurrent,
  markClipboardShare,
  reportClipboardFalsePositive,
  setClipboardHighEntropyDetection,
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

  it("forwards the rule list command", async () => {
    const rules = [makeClipboardRule()];
    vi.mocked(clipboardRulesList).mockResolvedValueOnce(rules);
    const commands = createCommands(vi.fn());

    await expect(commands.clipboardRulesList()).resolves.toEqual(rules);
    expect(clipboardRulesList).toHaveBeenCalledWith();
  });

  it("forwards a whole rule list to save and returns the normalized list", async () => {
    const rule = makeClipboardRule({ id: "", name: "  Project code  " });
    const saved = [makeClipboardRule({ id: "rule-generated", name: "Project code" })];
    vi.mocked(clipboardRulesSave).mockResolvedValueOnce(saved);
    const commands = createCommands(vi.fn());

    await expect(commands.clipboardRulesSave([rule])).resolves.toEqual(saved);
    expect(clipboardRulesSave).toHaveBeenCalledWith([rule]);
  });

  it("forwards imported JSON and returns the replaced list", async () => {
    const json = '{"version":1,"rules":[]}';
    const imported = [makeClipboardRule({ id: "rule-imported" })];
    vi.mocked(clipboardRulesImport).mockResolvedValueOnce(imported);
    const commands = createCommands(vi.fn());

    await expect(commands.clipboardRulesImport(json)).resolves.toEqual(imported);
    expect(clipboardRulesImport).toHaveBeenCalledWith(json);
  });

  it("forwards the rule copy command", async () => {
    vi.mocked(clipboardRulesCopy).mockResolvedValueOnce(undefined);
    const commands = createCommands(vi.fn());

    await expect(commands.clipboardRulesCopy()).resolves.toBeUndefined();
    expect(clipboardRulesCopy).toHaveBeenCalledWith();
  });

  it("forwards the export command and returns its JSON string", async () => {
    const exported = '{"version": 1, "rules": []}';
    vi.mocked(clipboardRulesExport).mockResolvedValueOnce(exported);
    const commands = createCommands(vi.fn());

    await expect(commands.clipboardRulesExport()).resolves.toBe(exported);
    expect(clipboardRulesExport).toHaveBeenCalledWith();
  });

  it("forwards the high-entropy switch and adopts the returned settings", async () => {
    const settings = makeSettings({ clipboard_high_entropy_detection: true });
    vi.mocked(setClipboardHighEntropyDetection).mockResolvedValueOnce(settings);
    const [snapshot, setSnapshot] = createSignal<AppSnapshot | null>(makeSnapshot());
    const refresh = vi.fn(async () => {});
    const commands = createClipboardCommands({
      store: { setSnapshot, snapshot, refresh: vi.fn() },
      refresh,
    });

    await expect(commands.setClipboardHighEntropyDetection(true)).resolves.toBe(settings);
    flush();

    expect(setClipboardHighEntropyDetection).toHaveBeenCalledWith(true);
    expect(refresh).toHaveBeenCalled();
    expect(snapshot()?.settings).toBe(settings);
  });

  it("keeps a missing snapshot missing when saving the high-entropy switch", async () => {
    const settings = makeSettings({ clipboard_high_entropy_detection: false });
    vi.mocked(setClipboardHighEntropyDetection).mockResolvedValueOnce(settings);
    const setSnapshot = vi.fn();
    const commands = createClipboardCommands({
      store: {
        setSnapshot: setSnapshot as unknown as Setter<AppSnapshot | null>,
        snapshot: () => null,
        refresh: vi.fn(),
      },
      refresh: vi.fn(async () => {}),
    });

    await commands.setClipboardHighEntropyDetection(false);

    const update = setSnapshot.mock.calls[0][0] as (
      previous: AppSnapshot | null,
    ) => AppSnapshot | null;
    expect(update(null)).toBeNull();
    expect(setClipboardHighEntropyDetection).toHaveBeenCalledWith(false);
  });
});
