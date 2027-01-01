import { createMemo, createSignal } from "solid-js";

import type { AppEventEnvelope, AppSnapshot } from "../../bindings";
import { cancelPairing as cancelPairingCommand, isDesktopRuntime } from "../../api/engine";
import { pendingOffers } from "../../lib/offers";
import { summarizeTransfers } from "../../lib/transfers";
import type { ChatBuffer } from "../chat-buffers";
import { createChatCommands } from "./commands/chat";
import { createClipboardCommands } from "./commands/clipboard";
import { createDeviceCommands } from "./commands/devices";
import { createFileCommands } from "./commands/files";
import { createPairingCommands } from "./commands/pairing";
import { createSettingsCommands } from "./commands/settings";
import { createTransferCommands } from "./commands/transfers";
import type { ChatStore } from "./chat";
import type { ClipboardStore } from "./clipboard";
import type { PairingStore } from "./pairing";
import type { TransferDrop, TransferStore } from "./transfers";
import type { EngineFailure, PairingChallenge, PairingNotice, ShellRequest } from "./types";

function createEngineSignals() {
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
  const [dragActive, setDragActive] = createSignal(false);
  const [drop, setDrop] = createSignal<TransferDrop | null>(null);
  const [clipboardReportsVersion, setClipboardReportsVersion] = createSignal(0);
  return {
    snapshot,
    setSnapshot,
    lastEvent,
    setLastEvent,
    eventCount,
    setEventCount,
    error,
    setError,
    loading,
    setLoading,
    pairing,
    setPairing,
    pairingNotice,
    setPairingNotice,
    pairingBusy,
    setPairingBusy,
    pairingError,
    setPairingError,
    shellRequest,
    setShellRequest,
    transferBusy,
    setTransferBusy,
    dragActive,
    setDragActive,
    drop,
    setDrop,
    clipboardReportsVersion,
    setClipboardReportsVersion,
  };
}

type Signals = ReturnType<typeof createEngineSignals>;

function createEngineMemos(snapshot: Signals["snapshot"]) {
  // Memoised, not plain accessors: the snapshot object is replaced up to ten
  // times a second per moving transfer, and every reader used to re-run its
  // filter and its JSX on each of those ticks even when its own slice had not
  // changed. Solid skips a memo whose value is the same reference.
  const transfers = createMemo(() => snapshot()?.transfers ?? []);
  const incomingOffers = createMemo(() => pendingOffers(transfers()));
  return {
    chatConversations: createMemo(() => snapshot()?.chat.conversations ?? []),
    chatMessages: createMemo(() => snapshot()?.chat.messages ?? []),
    clipboardShares: createMemo(() => snapshot()?.clipboard.shares ?? []),
    transfers,
    transferSummary: createMemo(() => summarizeTransfers(transfers())),
    incomingOffers,
    incomingOffer: createMemo(() => incomingOffers()[0] ?? null),
  };
}

function createEngineStores(
  signals: Signals,
  memos: ReturnType<typeof createEngineMemos>,
  refresh: () => Promise<void>,
) {
  const transferStore: TransferStore = {
    setSnapshot: signals.setSnapshot,
    transfers: memos.transfers,
    setDragActive: signals.setDragActive,
    setDrop: signals.setDrop,
  };
  const chatBuffers: ChatBuffer = new Map();
  const chatStore: ChatStore = { setSnapshot: signals.setSnapshot, buffers: chatBuffers };
  const clipboardStore: ClipboardStore = {
    setSnapshot: signals.setSnapshot,
    snapshot: signals.snapshot,
    refresh: () => void refresh(),
  };
  let pairingTimer: number | undefined;
  function clearPairingTimer() {
    if (pairingTimer !== undefined) {
      window.clearTimeout(pairingTimer);
      pairingTimer = undefined;
    }
  }
  const pairingStore: PairingStore = {
    pairing: signals.pairing,
    setPairing: signals.setPairing,
    setPairingBusy: signals.setPairingBusy,
    setPairingError: signals.setPairingError,
    setPairingNotice: signals.setPairingNotice,
    clearTimer: clearPairingTimer,
    armTimer: (delay, fire) => {
      pairingTimer = window.setTimeout(fire, delay);
    },
    refresh: () => void refresh(),
    cancel: (challengeId) => void cancelPairingCommand(challengeId).catch(() => undefined),
  };
  return { transferStore, chatStore, clipboardStore, pairingStore, chatBuffers, clearPairingTimer };
}

function createEngineCommands(
  signals: Signals,
  stores: ReturnType<typeof createEngineStores>,
  refresh: () => Promise<void>,
) {
  return {
    ...createChatCommands(stores.chatStore),
    ...createPairingCommands(stores.pairingStore),
    ...createClipboardCommands({
      store: stores.clipboardStore,
      refresh,
      onReportsChanged: () => signals.setClipboardReportsVersion((version) => version + 1),
    }),
    ...createTransferCommands({
      store: stores.transferStore,
      setTransferBusy: signals.setTransferBusy,
    }),
    ...createSettingsCommands({ setSnapshot: signals.setSnapshot }),
    ...createFileCommands(),
    ...createDeviceCommands({ setSnapshot: signals.setSnapshot, refresh }),
  };
}

/** Everything the provider reads and hands to the bridge, without the loop. */
export function useEngineState(refresh: () => Promise<void>) {
  const signals = createEngineSignals();
  const memos = createEngineMemos(signals.snapshot);
  const stores = createEngineStores(signals, memos, refresh);
  const commands = createEngineCommands(signals, stores, refresh);
  const desktop = isDesktopRuntime();
  // The platform separates the phone from the desktop shell; `desktop` cannot,
  // because the Android build exposes the same Tauri bridge. Before the first
  // snapshot arrives there is nothing to read, so the WebView's user agent is
  // the fallback - it is the only signal available that early.
  const mobile = () => {
    const platform = signals.snapshot()?.status.platform;
    if (platform) return platform === "android";
    return typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
  };
  const accessors = {
    snapshot: signals.snapshot,
    lastEvent: signals.lastEvent,
    eventCount: signals.eventCount,
    error: signals.error,
    loading: signals.loading,
    desktop,
    mobile,
    pairing: signals.pairing,
    pairingNotice: signals.pairingNotice,
    pairingBusy: signals.pairingBusy,
    pairingError: signals.pairingError,
    chatConversations: memos.chatConversations,
    chatMessages: memos.chatMessages,
    clipboardShares: memos.clipboardShares,
    transfers: memos.transfers,
    transferSummary: memos.transferSummary,
    shellRequest: signals.shellRequest,
    incomingOffer: memos.incomingOffer,
    incomingOffers: memos.incomingOffers,
    transferBusy: signals.transferBusy,
    dragActive: signals.dragActive,
    drop: signals.drop,
    clipboardReportsVersion: signals.clipboardReportsVersion,
  };
  return { ...signals, ...memos, ...stores, accessors, commands, desktop, mobile };
}
