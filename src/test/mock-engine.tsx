import { createSignal, type ParentProps } from "solid-js";
import { vi } from "vitest";
import { summarizeTransfers } from "../lib/transfers";
import type {
  AppSnapshot,
  ChatMessageView,
  ClipboardCustomRule,
  ClipboardManualMark,
  ClipboardReportInfo,
  ClipboardShareView,
  EngineStatusView,
  NetworkStatusView,
  RegisteredFileView,
  SettingsSnapshot,
  TransferSummary,
} from "../bindings";
import { EngineContext, type EngineContextValue, type PairingChallenge } from "../state/engine";
import {
  makeClipboardReportInfo,
  makeMessage,
  makeNetwork,
  makeRegisteredFile,
  makeSettings,
  makeShare,
  makeStatus,
  makeTransfer,
} from "./fixtures";

export type MockEngineOptions = Partial<EngineContextValue>;

/** Shared report-file state so a report from one component refreshes another. */
function createMockReports() {
  const [version, setVersion] = createSignal(0);
  let current = makeClipboardReportInfo();
  return {
    version,
    info: () => current,
    report: async () => {
      current = makeClipboardReportInfo({ count: current.count + 1 });
      setVersion((value) => value + 1);
      return current;
    },
    clear: async () => {
      current = makeClipboardReportInfo();
      return current;
    },
  };
}

/** Report and custom-rule command defaults, spread into the engine fixture. */
function clipboardCommandMocks(reports: ReturnType<typeof createMockReports>) {
  return {
    clipboardReportsInfo: vi.fn(async (): Promise<ClipboardReportInfo> => reports.info()),
    clipboardRulesList: vi.fn(async (): Promise<ClipboardCustomRule[]> => []),
    clipboardRulesSave: vi.fn(async (): Promise<ClipboardCustomRule[]> => []),
    clipboardRulesImport: vi.fn(async (): Promise<ClipboardCustomRule[]> => []),
    clipboardRulesExport: vi.fn(async () => ""),
    clipboardRulesCopy: vi.fn(async (): Promise<void> => {}),
    reportClipboardFalsePositive: vi.fn(reports.report),
    clearClipboardReports: vi.fn(reports.clear),
  };
}

/** Clipboard sensitivity switch defaults: echo the saved value in the snapshot. */
function clipboardSettingMocks() {
  return {
    setClipboardDetectSensitive: vi.fn(
      async (enabled: boolean): Promise<SettingsSnapshot> =>
        makeSettings({ clipboard_detect_sensitive: enabled }),
    ),
    setClipboardRedactSensitive: vi.fn(
      async (enabled: boolean): Promise<SettingsSnapshot> =>
        makeSettings({ clipboard_redact_sensitive: enabled }),
    ),
    setClipboardHighEntropyDetection: vi.fn(
      async (enabled: boolean): Promise<SettingsSnapshot> =>
        makeSettings({ clipboard_high_entropy_detection: enabled }),
    ),
  };
}

/**
 * Build a typed stand-in for the engine context. Tests only override the
 * accessors and actions they exercise; every other action is a spy that
 * resolves with a harmless fixture.
 */
export function createMockEngine(options: MockEngineOptions = {}): EngineContextValue {
  const snapshot = options.snapshot ?? (() => null as AppSnapshot | null);
  const reports = createMockReports();
  const base: EngineContextValue = {
    snapshot,
    lastEvent: () => null,
    eventCount: () => 0,
    error: () => null,
    loading: () => false,
    desktop: true,
    mobile: () => false,
    pairing: () => null,
    pairingNotice: () => null,
    pairingBusy: () => false,
    pairingError: () => null,
    chatConversations: () => snapshot()?.chat.conversations ?? [],
    chatMessages: () => snapshot()?.chat.messages ?? [],
    clipboardShares: () => snapshot()?.clipboard.shares ?? [],
    clipboardReportsVersion: reports.version,
    transfers: () => snapshot()?.transfers ?? [],
    transferSummary: () => summarizeTransfers(snapshot()?.transfers ?? []),
    shellRequest: () => null,
    clearShellRequest: vi.fn(),
    incomingOffer: () => null,
    incomingOffers: () => [],
    openReceivedTransfer: vi.fn(),
    setDeviceAutoAccept: vi.fn(),
    transferBusy: () => null,
    dragActive: () => false,
    drop: () => null,
    refresh: vi.fn(async () => {}),
    rotate: vi.fn(async (): Promise<EngineStatusView> => makeStatus()),
    pairStart: vi.fn(async () => {}),
    pairConfirm: vi.fn(async () => {}),
    pairCancel: vi.fn(async () => {}),
    removeTrust: vi.fn(async () => {}),
    openChat: vi.fn(async () => {}),
    sendChat: vi.fn(async (): Promise<ChatMessageView> => makeMessage()),
    retryChat: vi.fn(async (): Promise<ChatMessageView> => makeMessage()),
    deleteChat: vi.fn(async () => true),
    shareClipboard: vi.fn(async (): Promise<ClipboardShareView> => makeShare()),
    setClipboardPolicy: vi.fn(async () => {}),
    acceptClipboard: vi.fn(async (): Promise<ClipboardShareView> => makeShare()),
    rejectClipboard: vi.fn(async (): Promise<ClipboardShareView> => makeShare()),
    markClipboardCurrent: vi.fn(async (_mark: ClipboardManualMark) => {}),
    markClipboardShare: vi.fn(
      async (_offerId: string, mark: ClipboardManualMark): Promise<ClipboardShareView> =>
        makeShare(
          mark === "sensitive"
            ? { sensitivity: "secret", sensitivity_kinds: ["custom"] }
            : { sensitivity: "normal", sensitivity_kinds: [] },
        ),
    ),
    ...clipboardSettingMocks(),
    ...clipboardCommandMocks(reports),
    openClipboardReports: vi.fn(async () => {}),
    pickFile: vi.fn(async (): Promise<RegisteredFileView | null> => makeRegisteredFile()),
    registerFile: vi.fn(async (): Promise<RegisteredFileView> => makeRegisteredFile()),
    startTransfer: vi.fn(async (): Promise<TransferSummary> => makeTransfer()),
    pickFiles: vi.fn(async (): Promise<RegisteredFileView[]> => [makeRegisteredFile()]),
    pickFolder: vi.fn(async () => null),
    startFolder: vi.fn(async (): Promise<TransferSummary[]> => [makeTransfer()]),
    startTransfers: vi.fn(async (): Promise<TransferSummary[]> => [makeTransfer()]),
    setTransferConcurrency: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    setDeviceName: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    setAutoAccept: vi.fn(async (enabled: boolean) =>
      makeSettings({ auto_accept_transfers: enabled }),
    ),
    setNotifications: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    setDebugLogging: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    nearbyPeers: vi.fn(async () => []),
    pairManual: vi.fn(
      async (address: string): Promise<PairingChallenge> => ({
        challenge_id: "challenge-1",
        peer_device_id: address,
        peer_name: address,
        peer_platform: "android",
        direction: "initiator",
        sas: "123456",
        expires_at_ms: Date.now() + 120_000,
      }),
    ),
    pickSourceFiles: vi.fn(async () => []),
    exportFile: vi.fn(async () => "content://mock/export"),
    storageAvailable: vi.fn(async () => 1024 * 1024 * 1024),
    appLogTail: vi.fn(async () => []),
    openLogDir: vi.fn(async () => {}),
    localNetworkGranted: vi.fn(async () => true),
    sharedFiles: vi.fn(async () => ({ uris: [], device: null })),
    openSourceFile: vi.fn(async () => null),
    systemInsets: vi.fn(async () => ({ top: 0, bottom: 0 })),
    setChromeColor: vi.fn(async () => undefined),
    setReceiveDir: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    pickReceiveDir: vi.fn(async () => null),
    setAutoClipboard: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    setAutostart: vi.fn(async (): Promise<SettingsSnapshot> => makeSettings()),
    setNetworkSelection: vi.fn(async (): Promise<NetworkStatusView> => makeNetwork()),
    setIpPreference: vi.fn(
      async (preference: "ipv4" | "ipv6"): Promise<NetworkStatusView> =>
        makeNetwork({ ip_preference: preference }),
    ),
    clearDrop: vi.fn(),
    respondTransfer: vi.fn(async (): Promise<TransferSummary> => makeTransfer()),
    controlTransfer: vi.fn(async (): Promise<TransferSummary> => makeTransfer()),
    revealTransfer: vi.fn(async () => {}),
    deleteTransferFile: vi.fn(async () => {}),
    forwardTransfer: vi.fn(async (): Promise<TransferSummary[]> => [makeTransfer()]),
    clearPairingNotice: vi.fn(),
  };
  return { ...base, ...options };
}

export function MockEngineProvider(props: ParentProps<{ engine: EngineContextValue }>) {
  return <EngineContext value={props.engine}>{props.children}</EngineContext>;
}
