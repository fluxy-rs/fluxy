import type {
  ClipboardCustomRule,
  ClipboardManualMark,
  ClipboardReceivePolicy,
  ClipboardReportInfo,
  ClipboardShareView,
  SettingsSnapshot,
} from "../../../bindings";
import {
  acceptClipboard as acceptClipboardCommand,
  clearClipboardReports as clearClipboardReportsCommand,
  clipboardRulesCopy as clipboardRulesCopyCommand,
  clipboardRulesExport as clipboardRulesExportCommand,
  clipboardRulesImport as clipboardRulesImportCommand,
  clipboardRulesList as clipboardRulesListCommand,
  clipboardRulesSave as clipboardRulesSaveCommand,
  clipboardReportsInfo as clipboardReportsInfoCommand,
  markClipboardCurrent as markClipboardCurrentCommand,
  markClipboardShare as markClipboardShareCommand,
  openClipboardReports as openClipboardReportsCommand,
  reportClipboardFalsePositive as reportClipboardFalsePositiveCommand,
  rejectClipboard as rejectClipboardCommand,
  setClipboardHighEntropyDetection as setClipboardHighEntropyDetectionCommand,
  setClipboardPolicy as setClipboardPolicyCommand,
  shareClipboard as shareClipboardCommand,
} from "../../../api/engine";
import { type ClipboardStore, upsertClipboardShare } from "../clipboard";

export interface ClipboardCommandsDeps {
  store: ClipboardStore;
  refresh: () => Promise<void>;
  /** Notify the report settings section that the local file gained an entry. */
  onReportsChanged?: () => void;
}

export interface ClipboardCommands {
  shareClipboard: (deviceId: string) => Promise<ClipboardShareView>;
  acceptClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
  rejectClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
  markClipboardCurrent: (mark: ClipboardManualMark) => Promise<void>;
  markClipboardShare: (offerId: string, mark: ClipboardManualMark) => Promise<ClipboardShareView>;
  setClipboardPolicy: (deviceId: string, policy: ClipboardReceivePolicy) => Promise<void>;
  setClipboardHighEntropyDetection: (enabled: boolean) => Promise<SettingsSnapshot>;
  clipboardReportsInfo: () => Promise<ClipboardReportInfo>;
  clipboardRulesList: () => Promise<ClipboardCustomRule[]>;
  clipboardRulesSave: (rules: ClipboardCustomRule[]) => Promise<ClipboardCustomRule[]>;
  clipboardRulesImport: (json: string) => Promise<ClipboardCustomRule[]>;
  clipboardRulesExport: () => Promise<string>;
  clipboardRulesCopy: () => Promise<void>;
  reportClipboardFalsePositive: (offerId: string) => Promise<ClipboardReportInfo>;
  clearClipboardReports: () => Promise<ClipboardReportInfo>;
  openClipboardReports: () => Promise<void>;
}

export function createClipboardCommands({
  store,
  refresh,
  onReportsChanged,
}: ClipboardCommandsDeps): ClipboardCommands {
  return {
    async shareClipboard(deviceId) {
      const share = await shareClipboardCommand(deviceId);
      upsertClipboardShare(store, share);
      return share;
    },
    async acceptClipboard(deviceId, offerId) {
      const share = await acceptClipboardCommand(deviceId, offerId);
      upsertClipboardShare(store, share);
      return share;
    },
    async rejectClipboard(deviceId, offerId) {
      const share = await rejectClipboardCommand(deviceId, offerId);
      upsertClipboardShare(store, share);
      return share;
    },
    async markClipboardCurrent(mark) {
      await markClipboardCurrentCommand(mark);
    },
    async markClipboardShare(offerId, mark) {
      const share = await markClipboardShareCommand(offerId, mark);
      upsertClipboardShare(store, share);
      return share;
    },
    async setClipboardPolicy(deviceId, policy) {
      await setClipboardPolicyCommand(deviceId, policy);
      await refresh();
    },
    async setClipboardHighEntropyDetection(enabled) {
      const settings = await setClipboardHighEntropyDetectionCommand(enabled);
      store.setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
      // Re-read the full snapshot after the save so a stale refresh captured
      // before this write cannot leave another switch (for example auto-send)
      // showing the old value.
      await refresh();
      return settings;
    },
    clipboardReportsInfo: () => clipboardReportsInfoCommand(),
    clipboardRulesList: () => clipboardRulesListCommand(),
    clipboardRulesSave: (rules) => clipboardRulesSaveCommand(rules),
    clipboardRulesImport: (json) => clipboardRulesImportCommand(json),
    clipboardRulesExport: () => clipboardRulesExportCommand(),
    clipboardRulesCopy: () => clipboardRulesCopyCommand(),
    async reportClipboardFalsePositive(offerId) {
      const info = await reportClipboardFalsePositiveCommand(offerId);
      onReportsChanged?.();
      return info;
    },
    clearClipboardReports: () => clearClipboardReportsCommand(),
    openClipboardReports: () => openClipboardReportsCommand(),
  };
}
