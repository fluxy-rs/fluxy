import { pendingOffers } from "../lib/offers";
import { type TransferDrop, type TransferStore, applyTransferEvent } from "./engine/transfers";

export type { TransferDrop } from "./engine/transfers";
import { type ChatBuffer, mergeChatBuffers, pruneChatBuffers } from "./chat-buffers";
import { type ClipboardStore, applyClipboardEvent } from "./engine/clipboard";
import { type ChatStore, applyChatEvent } from "./engine/chat";
import { toFailure } from "./engine/failure";
import { type PairingStore, applyPairingEvent } from "./engine/pairing";
import { createChatCommands } from "./engine/commands/chat";
import { createClipboardCommands } from "./engine/commands/clipboard";
import { createPairingCommands } from "./engine/commands/pairing";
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
  getStateSnapshot,
  isDesktopRuntime,
  pickFile as pickFileCommand,
  pickFiles as pickFilesCommand,
  pickFolder as pickFolderCommand,
  registerFile as registerFileCommand,
  removeTrust as removeTrustCommand,
  setDeviceName as setDeviceNameCommand,
  pickSourceFile as pickSourceFileCommand,
  exportFile as exportFileCommand,
  storageAvailable as storageAvailableCommand,
  sharedFiles as sharedFilesCommand,
  openSourceFile as openSourceFileCommand,
  systemInsets as systemInsetsCommand,
  setChromeColor as setChromeColorCommand,
  setReceiveDir as setReceiveDirCommand,
  pickReceiveDir as pickReceiveDirCommand,
  setNetworkSelection as setNetworkSelectionCommand,
  setNotifications as setNotificationsCommand,
  setAutoAccept as setAutoAcceptCommand,
  setAutoClipboard as setAutoClipboardCommand,
  setAutostart as setAutostartCommand,
  rotateIdentity,
  setDeviceAutoAccept as setDeviceAutoAcceptCommand,
  setShellLabels as setShellLabelsCommand,
  appLogTail as appLogTailCommand,
  localNetworkGranted as localNetworkGrantedCommand,
  subscribeEvents,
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
  // Memoised, not plain accessors: the snapshot object is replaced up to ten
  // times a second per moving transfer, and every reader below used to re-run
  // its filter and its JSX on each of those ticks even when its own slice had
  // not changed. Solid skips a memo whose value is the same reference.
  const chatConversations = createMemo(() => snapshot()?.chat.conversations ?? []);
  const chatMessages = createMemo(() => snapshot()?.chat.messages ?? []);
  const clipboardShares = createMemo(() => snapshot()?.clipboard.shares ?? []);
  const transfers = createMemo(() => snapshot()?.transfers ?? []);
  const transferStore: TransferStore = { setSnapshot, transfers, setDragActive, setDrop };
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

  let expectedSeq = 0;
  let currentSnapshotVersion = 0;
  let refreshing: Promise<void> | null = null;
  let refreshPending = false;
  let disposed = false;

  const desktop = isDesktopRuntime();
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

  async function refreshInternal(initial: boolean): Promise<void> {
    if (!desktop) {
      setError({
        code: "desktop_runtime",
        message: "The local engine is only available in the desktop shell.",
        detail: "Run bun run tauri:dev to start the Tauri shell.",
      });
      setLoading(false);
      return;
    }

    if (refreshing) {
      // Coalesce concurrent callers, but do not let an older in-flight
      // snapshot satisfy a newer event. Run once more after it settles.
      refreshPending = true;
      return refreshing;
    }

    if (initial) {
      setLoading(true);
    }

    const task = (async () => {
      try {
        const next = mergeChatBuffers(chatBuffers, await getStateSnapshot());
        if (disposed) {
          return;
        }
        if (next.snapshot_version < currentSnapshotVersion) {
          // A response captured before the latest chat event must not roll
          // delivered/failed messages back to sending.
          return;
        }
        setSnapshot(next);
        pruneChatBuffers(chatBuffers, next);
        expectedSeq = Math.max(expectedSeq, next.seq);
        currentSnapshotVersion = Math.max(currentSnapshotVersion, next.snapshot_version);
        setError(null);
      } catch (cause) {
        if (!disposed) {
          setError(toFailure(cause));
        }
      } finally {
        if (!disposed) {
          setLoading(false);
        }
      }
    })();
    refreshing = task;

    try {
      await task;
    } finally {
      refreshing = null;
    }

    if (refreshPending && !disposed) {
      refreshPending = false;
      void refreshInternal(false);
    }
  }

  function clearPairingTimer() {
    if (pairingTimer !== undefined) {
      window.clearTimeout(pairingTimer);
      pairingTimer = undefined;
    }
  }

  function handleEvent(envelope: AppEventEnvelope) {
    if (disposed || envelope.seq <= expectedSeq) {
      return;
    }

    setLastEvent(envelope);
    setEventCount((count) => count + 1);

    if (envelope.event.category === "shell") {
      // Native chrome cannot navigate the WebView, so it asks the UI to.
      setShellRequest(envelope.event.data);
      expectedSeq = Math.max(expectedSeq, envelope.seq);
      currentSnapshotVersion = Math.max(currentSnapshotVersion, envelope.snapshot_version);
      return;
    }

    if (envelope.event.category === "clipboard") {
      applyClipboardEvent(clipboardStore, envelope.event.data);
      if (envelope.seq > expectedSeq + 1) {
        void refreshInternal(false);
      }
      expectedSeq = Math.max(expectedSeq, envelope.seq);
      currentSnapshotVersion = Math.max(currentSnapshotVersion, envelope.snapshot_version);
      return;
    }

    if (envelope.event.category === "chat") {
      applyChatEvent(chatStore, envelope.event.data);
      // Chat events carry the complete delta for the transcript. Applying
      // them directly avoids a snapshot round trip for every message and,
      // importantly, avoids an older in-flight snapshot overwriting a newer
      // delivered/failed state. A real gap still reconciles non-chat state.
      if (envelope.seq > expectedSeq + 1) {
        void refreshInternal(false);
      }
      expectedSeq = Math.max(expectedSeq, envelope.seq);
      currentSnapshotVersion = Math.max(currentSnapshotVersion, envelope.snapshot_version);
      return;
    }

    if (envelope.event.category === "transfer") {
      applyTransferEvent(transferStore, envelope.event.data);
      // A transfer event carries the complete delta for one record. Applying
      // it directly avoids a snapshot round trip per throttled progress tick.
      if (envelope.seq > expectedSeq + 1) {
        void refreshInternal(false);
      }
      expectedSeq = Math.max(expectedSeq, envelope.seq);
      currentSnapshotVersion = Math.max(currentSnapshotVersion, envelope.snapshot_version);
      return;
    }

    if (envelope.event.category === "pairing") {
      applyPairingEvent(pairingStore, envelope.event.data);
    } else if (
      envelope.event.category === "peer" ||
      envelope.event.category === "trust" ||
      (envelope.event.category === "engine" && envelope.event.data.type === "network_changed")
    ) {
      void refreshInternal(false);
    }

    if (
      currentSnapshotVersion === 0 ||
      envelope.snapshot_version !== currentSnapshotVersion ||
      envelope.seq !== expectedSeq + 1
    ) {
      // A gap or version change means incremental state is no longer trusted.
      // Rebuild from state_snapshot before accepting more events.
      void refreshInternal(false);
      return;
    }

    expectedSeq = envelope.seq;
  }

  async function subscribe() {
    try {
      const info = await subscribeEvents(handleEvent);
      if (disposed) {
        return;
      }
      if (info.seq > expectedSeq || info.snapshot_version !== currentSnapshotVersion) {
        await refreshInternal(false);
      }
    } catch (cause) {
      if (!disposed) {
        setError(toFailure(cause));
      }
    }
  }

  async function rotate(): Promise<EngineStatusView> {
    const status = await rotateIdentity();
    await refreshInternal(false);
    return status;
  }

  async function removeTrust(deviceId: string): Promise<void> {
    await removeTrustCommand(deviceId);
    await refreshInternal(false);
  }

  async function setDeviceAutoAccept(deviceId: string, policy: DeviceAutoAccept): Promise<void> {
    await setDeviceAutoAcceptCommand(deviceId, policy);
    await refreshInternal(false);
  }

  async function pickFile(title: string | null): Promise<RegisteredFileView | null> {
    return pickFileCommand(title);
  }

  async function registerFile(path: string): Promise<RegisteredFileView> {
    return registerFileCommand(path);
  }

  async function pickFiles(title: string | null): Promise<RegisteredFileView[]> {
    return pickFilesCommand(title);
  }

  async function pickFolder(title: string | null): Promise<RegisteredFolderView | null> {
    return pickFolderCommand(title);
  }

  async function setDeviceName(name: string): Promise<SettingsSnapshot> {
    const settings = await setDeviceNameCommand(name);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function setChromeColor(color: string): Promise<void> {
    return setChromeColorCommand(color);
  }

  async function systemInsets(): Promise<SystemInsets> {
    return systemInsetsCommand();
  }

  async function pickSourceFile(): Promise<RegisteredFileView | null> {
    return pickSourceFileCommand();
  }

  async function exportFile(path: string, name: string, mime: string): Promise<string> {
    return exportFileCommand(path, name, mime);
  }

  async function storageAvailable(): Promise<number> {
    return storageAvailableCommand();
  }

  async function localNetworkGranted(): Promise<boolean> {
    return localNetworkGrantedCommand();
  }

  async function appLogTail(limit?: number): Promise<string[]> {
    return appLogTailCommand(limit);
  }

  async function sharedFiles(): Promise<{ uris: string[]; device: string | null }> {
    return sharedFilesCommand();
  }

  async function openSourceFile(uri: string): Promise<RegisteredFileView | null> {
    return openSourceFileCommand(uri);
  }

  async function setReceiveDir(directory: string | null): Promise<SettingsSnapshot> {
    const settings = await setReceiveDirCommand(directory);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function pickReceiveDir(title: string | null): Promise<string | null> {
    return pickReceiveDirCommand(title);
  }

  async function setAutoAccept(enabled: boolean): Promise<SettingsSnapshot> {
    const settings = await setAutoAcceptCommand(enabled);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function setNotifications(enabled: boolean): Promise<SettingsSnapshot> {
    const settings = await setNotificationsCommand(enabled);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function setAutoClipboard(enabled: boolean): Promise<SettingsSnapshot> {
    const settings = await setAutoClipboardCommand(enabled);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function setAutostart(enabled: boolean): Promise<SettingsSnapshot> {
    const settings = await setAutostartCommand(enabled);
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  }

  async function setNetworkSelection(
    mode: "auto" | "manual",
    interfaceId: string | null,
    address: string | null,
  ): Promise<NetworkStatusView> {
    const view = await setNetworkSelectionCommand(mode, interfaceId, address);
    // Show the new selection immediately; the rebind that follows publishes its
    // own state through the snapshot.
    setSnapshot((previous) => (previous ? { ...previous, network: view } : previous));
    await refreshInternal(false);
    return view;
  }

  function clearPairingNotice() {
    setPairingNotice(null);
  }

  onSettled(() => {
    void (async () => {
      await refreshInternal(true);
      if (disposed || !desktop) {
        return;
      }
      if (snapshot()) {
        await subscribe();
      }
    })();
  });

  onCleanup(() => {
    disposed = true;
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
        rotate,
        ...pairingCommands,
        removeTrust,
        ...chatCommands,
        ...clipboardCommands,
        setDeviceAutoAccept,
        pickFile,
        registerFile,
        pickFiles,
        pickFolder,
        appLogTail,
        localNetworkGranted,
        setDeviceName,

        pickSourceFile,
        exportFile,
        storageAvailable,
        sharedFiles,
        openSourceFile,
        systemInsets,
        setChromeColor,
        setReceiveDir,
        pickReceiveDir,
        setNotifications,
        setAutoAccept,
        setAutoClipboard,
        setAutostart,
        setNetworkSelection,
        ...transferCommands,
        clearPairingNotice,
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
