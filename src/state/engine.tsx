import { pendingOffers } from "../lib/offers";
import { type TransferDrop, type TransferStore } from "./engine/transfers";
import type { ChatBuffer } from "./chat-buffers";
import type { ClipboardStore } from "./engine/clipboard";
import type { ChatStore } from "./engine/chat";
import type { PairingStore } from "./engine/pairing";

export type { TransferDrop } from "./engine/transfers";
import { createEventPipeline } from "./engine/pipeline";
import { createChatCommands } from "./engine/commands/chat";
import { createClipboardCommands } from "./engine/commands/clipboard";
import { createPairingCommands } from "./engine/commands/pairing";
import { createDeviceCommands } from "./engine/commands/devices";
import { createFileCommands } from "./engine/commands/files";
import { createSettingsCommands } from "./engine/commands/settings";
import { createTransferCommands } from "./engine/commands/transfers";
import type { EngineFailure, PairingChallenge, PairingNotice, ShellRequest } from "./engine/types";
import {
  createContext,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onSettled,
  useContext,
  type Accessor,
  type ParentProps,
} from "solid-js";
import type {
  AppEventEnvelope,
  AppSnapshot,
  ChatConversationView,
  ChatMessageView,
  ClipboardReceivePolicy,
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
} from "../bindings";
import {
  cancelPairing as cancelPairingCommand,
  isDesktopRuntime,
  setShellLabels as setShellLabelsCommand,
} from "../api/engine";
import { useI18n } from "../i18n";
import { shellLabels } from "./shell-labels";

export type {
  EngineFailure,
  PairingChallenge,
  PairingNotice,
  ShellRequest,
} from "./engine/types";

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
  transfers: Accessor<TransferSummary[]>;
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
  transferError: Accessor<EngineFailure | null>;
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
  shareClipboard: (deviceId: string) => Promise<ClipboardShareView>;
  setClipboardPolicy: (deviceId: string, policy: ClipboardReceivePolicy) => Promise<void>;
  setDeviceAutoAccept: (deviceId: string, policy: DeviceAutoAccept) => Promise<void>;
  acceptClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
  rejectClipboard: (deviceId: string, offerId: string) => Promise<ClipboardShareView>;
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
  pickSourceFile: () => Promise<RegisteredFileView | null>;
  /** Copy a received file into the platform downloads (mobile only). */
  exportFile: (path: string, name: string, mime: string) => Promise<string>;
  /** Free bytes on the receiving volume (mobile only). */
  storageAvailable: () => Promise<number>;
  /** Whether Android lets the app use the local network. */
  localNetworkGranted: () => Promise<boolean>;

  /** Recent application log lines, oldest first. */
  appLogTail: (limit?: number) => Promise<string[]>;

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
  clearTransferError: () => void;
  clearPairingNotice: () => void;
};

export const EngineContext = createContext<EngineContextValue>();

export function EngineProvider(props: ParentProps) {
  const [snapshot, setSnapshot] = createSignal<AppSnapshot | null>(null);
  const [lastEvent, setLastEvent] = createSignal<AppEventEnvelope | null>(null);
  const [eventCount, setEventCount] = createSignal(0);
  const [error, setError] = createSignal<EngineFailure | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [pairing, setPairing] = createSignal<PairingChallenge | null>(null);
  const [pairingNotice, setPairingNotice] = createSignal<PairingNotice | null>(null);
  const [pairingBusy, setPairingBusy] = createSignal(false);
  const [pairingError, setPairingError] = createSignal<EngineFailure | null>(null);
  const [shellRequest, setShellRequest] = createSignal<ShellRequest | null>(null);
  const [transferBusy, setTransferBusy] = createSignal<string | null>(null);
  const [transferError, setTransferError] = createSignal<EngineFailure | null>(null);
  const [dragActive, setDragActive] = createSignal(false);
  const [drop, setDrop] = createSignal<TransferDrop | null>(null);
  // Filled once the pipeline exists; every store below calls it lazily so the
  // construction order stays readable.
  let refreshInternal: (initial: boolean) => Promise<void> = async () => {};
  // Memoised, not plain accessors: the snapshot object is replaced up to ten
  // times a second per moving transfer, and every reader below used to re-run
  // its filter and its JSX on each of those ticks even when its own slice had
  // not changed. Solid skips a memo whose value is the same reference.
  const chatConversations = createMemo(() => snapshot()?.chat.conversations ?? []);
  const chatMessages = createMemo(() => snapshot()?.chat.messages ?? []);
  const clipboardShares = createMemo(() => snapshot()?.clipboard.shares ?? []);
  const transfers = createMemo(() => snapshot()?.transfers ?? []);
  const transferStore: TransferStore = { setSnapshot, transfers, setDragActive, setDrop };
  const fileCommands = createFileCommands();
  const deviceCommands = createDeviceCommands({
    setSnapshot,
    refresh: () => refreshInternal(false),
  });
  const settingsCommands = createSettingsCommands({ setSnapshot });
  const transferCommands = createTransferCommands({
    store: transferStore,
    setTransferBusy,
    setTransferError,
  });
  const incomingOffers = createMemo(() => pendingOffers(transfers()));
  const incomingOffer = createMemo(() => incomingOffers()[0] ?? null);
  const chatBuffers: ChatBuffer = new Map();
  const chatStore: ChatStore = { setSnapshot, buffers: chatBuffers };
  const clipboardStore: ClipboardStore = {
    setSnapshot,
    snapshot,
    refresh: () => void refreshInternal(false),
  };
  const chatCommands = createChatCommands(chatStore);
  const clipboardCommands = createClipboardCommands({
    store: clipboardStore,
    refresh: () => refreshInternal(false),
  });
  let pairingTimer: number | undefined;
  const pairingStore: PairingStore = {
    pairing,
    setPairing,
    setPairingBusy,
    setPairingError,
    setPairingNotice,
    clearTimer: clearPairingTimer,
    armTimer: (delay, fire) => {
      pairingTimer = window.setTimeout(fire, delay);
    },
    refresh: () => void refreshInternal(false),
    cancel: (challengeId) => void cancelPairingCommand(challengeId).catch(() => undefined),
  };
  const pairingCommands = createPairingCommands(pairingStore);

  const desktop = isDesktopRuntime();
  const pipeline = createEventPipeline({
    desktop,
    setSnapshot,
    setError,
    setLoading,
    setLastEvent,
    setEventCount,
    setShellRequest,
    chatBuffers,
    transferStore,
    chatStore,
    clipboardStore,
    pairingStore,
  });
  refreshInternal = pipeline.refresh;
  // The platform separates the phone from the desktop shell; `desktop` cannot,
  // because the Android build exposes the same Tauri bridge. Before the first
  // snapshot arrives there is nothing to read, so the WebView's user agent is
  // the fallback - it is the only signal available that early.
  const mobile = () => {
    const platform = snapshot()?.status.platform;
    if (platform) return platform === "android";
    return typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
  };
  const { t, locale } = useI18n();

  // Native labels follow the language; the command is the side effect.
  createEffect(
    () => locale(),
    () => {
      if (!desktop) return;
      void setShellLabelsCommand(shellLabels(t)).catch(() => {
        // Native labels are non-critical; the app remains usable without them.
      });
    },
  );

  function clearPairingTimer() {
    if (pairingTimer !== undefined) {
      window.clearTimeout(pairingTimer);
      pairingTimer = undefined;
    }
  }

  onSettled(() => {
    void (async () => {
      await refreshInternal(true);
      if (!desktop) {
        return;
      }
      if (snapshot()) {
        await pipeline.subscribe();
      }
    })();
  });

  onCleanup(() => {
    pipeline.dispose();
    clearPairingTimer();
  });

  return (
    <EngineContext
      value={{
        snapshot,
        lastEvent,
        eventCount,
        error,
        loading,
        desktop,
        mobile,
        pairing,
        pairingNotice,
        pairingBusy,
        pairingError,
        chatConversations,
        chatMessages,
        clipboardShares,
        transfers,
        shellRequest,
        clearShellRequest: () => setShellRequest(null),
        incomingOffer,
        incomingOffers,
        transferBusy,
        transferError,
        dragActive,
        drop,
        refresh: () => refreshInternal(false),
        ...pairingCommands,
        ...chatCommands,
        ...clipboardCommands,
        ...fileCommands,
        ...deviceCommands,
        ...settingsCommands,
        ...transferCommands,
      }}
    >
      {props.children}
    </EngineContext>
  );
}

export function useEngine(): EngineContextValue {
  const value = useContext(EngineContext);
  if (!value) {
    throw new Error("useEngine must be used inside EngineProvider");
  }
  return value;
}
