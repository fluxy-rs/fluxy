import type { Accessor } from "solid-js";

import type {
  AppEventEnvelope,
  AppSnapshot,
  ChatConversationView,
  ChatMessageView,
  ClipboardCustomRule,
  ClipboardManualMark,
  ClipboardReceivePolicy,
  ClipboardReportInfo,
  ClipboardShareView,
  DeviceAutoAccept,
  EngineStatusView,
  NearbyPeerView,
  NetworkStatusView,
  RegisteredFileView,
  RegisteredFolderView,
  SettingsSnapshot,
  SystemInsets,
  TransferAction,
  TransferSummary,
} from "../../bindings";
import type { EngineFailure, PairingChallenge, PairingNotice, ShellRequest } from "./types";
import type { TransferDrop } from "./transfers";
import type { TransferSummaryState } from "../../lib/transfers";
// Exported so the Vitest mock engine can provide the same contract without
// starting Tauri. Production components consume it through useEngine().
export type EngineContextValue = {
  snapshot: Accessor<AppSnapshot | null>;
  lastEvent: Accessor<AppEventEnvelope | null>;
  eventCount: Accessor<number>;
  error: Accessor<EngineFailure | null>;
  loading: Accessor<boolean>;
  desktop: boolean;
  /**
   * Whether this is a phone or tablet. `desktop` only asks whether the Tauri
   * bridge exists, which is equally true inside the Android shell, so
   * desktop-only chrome (login item, tray) must ask this instead.
   */
  mobile: Accessor<boolean>;
  pairing: Accessor<PairingChallenge | null>;
  pairingNotice: Accessor<PairingNotice | null>;
  pairingBusy: Accessor<boolean>;
  pairingError: Accessor<EngineFailure | null>;
  chatConversations: Accessor<ChatConversationView[]>;
  chatMessages: Accessor<ChatMessageView[]>;
  clipboardShares: Accessor<ClipboardShareView[]>;
  /** Increments when a report is filed from this UI, so settings refresh its count. */
  clipboardReportsVersion: Accessor<number>;
  transfers: Accessor<TransferSummary[]>;
  /** One shared derived summary for the shell chrome (rail, footer, tab bar). */
  transferSummary: Accessor<TransferSummaryState>;
  /** Set when native chrome (the tray) asks the UI to show a route. */
  shellRequest: Accessor<ShellRequest | null>;
  clearShellRequest: () => void;
  incomingOffer: Accessor<TransferSummary | null>;
  /**
   * Every offer the prompt is currently answering. A batch arrives as one
   * offer per file, and asking the receiver to confirm each separately is
   * asking the same question N times.
   */
  incomingOffers: Accessor<TransferSummary[]>;
  transferBusy: Accessor<string | null>;
  dragActive: Accessor<boolean>;
  drop: Accessor<TransferDrop | null>;
  refresh: () => Promise<void>;
  rotate: () => Promise<EngineStatusView>;
  pairStart: (deviceId: string) => Promise<void>;
  pairConfirm: () => Promise<void>;
  pairCancel: () => Promise<void>;
  removeTrust: (deviceId: string) => Promise<void>;
  openChat: (deviceId: string) => Promise<void>;
  sendChat: (deviceId: string, text: string) => Promise<ChatMessageView>;
  retryChat: (deviceId: string, messageId: string) => Promise<ChatMessageView>;
  deleteChat: (messageId: string) => Promise<boolean>;
  shareClipboard: (deviceId: string) => Promise<ClipboardShareView>;
  setClipboardPolicy: (deviceId: string, policy: ClipboardReceivePolicy) => Promise<void>;
  setDeviceAutoAccept: (deviceId: string, policy: DeviceAutoAccept) => Promise<void>;
  acceptClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
  rejectClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
  markClipboardCurrent: (mark: ClipboardManualMark) => Promise<void>;
  markClipboardShare: (offerId: string, mark: ClipboardManualMark) => Promise<ClipboardShareView>;
  setClipboardDetectSensitive: (enabled: boolean) => Promise<SettingsSnapshot>;
  setClipboardRedactSensitive: (enabled: boolean) => Promise<SettingsSnapshot>;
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
  pickFile: (title: string | null) => Promise<RegisteredFileView | null>;
  registerFile: (path: string) => Promise<RegisteredFileView>;
  startTransfer: (deviceId: string, fileId: string) => Promise<TransferSummary>;
  pickFiles: (title: string | null) => Promise<RegisteredFileView[]>;
  pickFolder: (title: string | null) => Promise<RegisteredFolderView | null>;
  startFolder: (deviceId: string, folderId: string) => Promise<TransferSummary[]>;
  startTransfers: (deviceId: string, fileIds: string[]) => Promise<TransferSummary[]>;
  setTransferConcurrency: (limit: number) => Promise<SettingsSnapshot>;
  setDeviceName: (name: string) => Promise<SettingsSnapshot>;
  pairManual: (address: string, fingerprint: string) => Promise<PairingChallenge>;
  nearbyPeers: () => Promise<NearbyPeerView[]>;
  pickSourceFiles: () => Promise<RegisteredFileView[]>;
  /** Copy a received file into the platform downloads (mobile only). */
  exportFile: (path: string, name: string, mime: string) => Promise<string>;
  /** Free bytes on the receiving volume (mobile only). */
  storageAvailable: () => Promise<number>;
  /** Whether Android lets the app use the local network. */
  localNetworkGranted: () => Promise<boolean>;

  /** Recent application log lines, oldest first. */
  appLogTail: (limit?: number) => Promise<string[]>;
  /** Open the runtime log directory in the platform file manager (desktop only). */
  openLogDir: () => Promise<void>;

  /** Shared URIs plus any device a deep link named (mobile only). */
  sharedFiles: () => Promise<{ uris: string[]; device: string | null }>;
  /** Register a content URI we were handed (mobile only). */
  openSourceFile: (uri: string) => Promise<RegisteredFileView | null>;
  systemInsets: () => Promise<SystemInsets>;
  setChromeColor: (color: string) => Promise<void>;
  setReceiveDir: (directory: string | null) => Promise<SettingsSnapshot>;
  pickReceiveDir: (title: string | null) => Promise<string | null>;
  setNotifications: (enabled: boolean) => Promise<SettingsSnapshot>;
  setDebugLogging: (enabled: boolean) => Promise<SettingsSnapshot>;
  setAutoAccept: (enabled: boolean) => Promise<SettingsSnapshot>;
  setAutoClipboard: (enabled: boolean) => Promise<SettingsSnapshot>;
  setAutostart: (enabled: boolean) => Promise<SettingsSnapshot>;
  setNetworkSelection: (
    mode: "auto" | "manual",
    interfaceId: string | null,
    address: string | null,
  ) => Promise<NetworkStatusView>;
  setIpPreference: (preference: "ipv4" | "ipv6") => Promise<NetworkStatusView>;
  clearDrop: () => void;
  openReceivedTransfer: (transferId: string) => Promise<void>;
  respondTransfer: (transferId: string, accepted: boolean) => Promise<TransferSummary>;
  controlTransfer: (transferId: string, action: TransferAction) => Promise<TransferSummary>;
  /// Show a finished transfer's file in the platform's file manager.
  revealTransfer: (transferId: string) => Promise<void>;
  /// Delete the local file behind a finished transfer.
  deleteTransferFile: (transferId: string) => Promise<void>;
  /// Send the same file to another trusted device.
  forwardTransfer: (transferId: string, deviceId: string) => Promise<TransferSummary[]>;
  clearPairingNotice: () => void;
};
