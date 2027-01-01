import type {
  ClipboardManualMark,
  ClipboardReceivePolicy,
  ClipboardReportInfo,
  ClipboardShareView,
} from "../../../bindings";
import {
  acceptClipboard as acceptClipboardCommand,
  clearClipboardReports as clearClipboardReportsCommand,
  clipboardReportsInfo as clipboardReportsInfoCommand,
  markClipboardCurrent as markClipboardCurrentCommand,
  markClipboardShare as markClipboardShareCommand,
  openClipboardReports as openClipboardReportsCommand,
  reportClipboardFalsePositive as reportClipboardFalsePositiveCommand,
  rejectClipboard as rejectClipboardCommand,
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
  clipboardReportsInfo: () => Promise<ClipboardReportInfo>;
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
    clipboardReportsInfo: () => clipboardReportsInfoCommand(),
    async reportClipboardFalsePositive(offerId) {
      const info = await reportClipboardFalsePositiveCommand(offerId);
      onReportsChanged?.();
      return info;
    },
    clearClipboardReports: () => clearClipboardReportsCommand(),
    openClipboardReports: () => openClipboardReportsCommand(),
  };
}
