import type { Setter } from "solid-js";

import type { AppEventEnvelope, AppSnapshot } from "../../bindings";
import { getStateSnapshot, subscribeEvents } from "../../api/engine";
import { type ChatBuffer, mergeChatBuffers, pruneChatBuffers } from "../chat-buffers";
import { type ChatStore, applyChatEvent } from "./chat";
import { type ClipboardStore, applyClipboardEvent } from "./clipboard";
import { toFailure } from "./failure";
import { applyPairingEvent, type PairingStore } from "./pairing";
import { type TransferStore, applyTransferEvent } from "./transfers";
import type { EngineFailure, ShellRequest } from "./types";

export interface PipelineDeps {
  desktop: boolean;
  setSnapshot: Setter<AppSnapshot | null>;
  setError: Setter<EngineFailure | null>;
  setLoading: Setter<boolean>;
  setLastEvent: Setter<AppEventEnvelope | null>;
  setEventCount: Setter<number>;
  setShellRequest: Setter<ShellRequest | null>;
  chatBuffers: ChatBuffer;
  transferStore: TransferStore;
  chatStore: ChatStore;
  clipboardStore: ClipboardStore;
  pairingStore: PairingStore;
}

export interface EventPipeline {
  refresh: (initial: boolean) => Promise<void>;
  handleEvent: (envelope: AppEventEnvelope) => void;
  subscribe: () => Promise<void>;
  dispose: () => void;
}

/** The counters and the in-flight promise both entry points share. */
interface PipelineState {
  expectedSeq: number;
  currentSnapshotVersion: number;
  refreshing: Promise<void> | null;
  refreshPending: boolean;
  /** Callers waiting for the refresh that will run after the in-flight one. */
  waiters: Array<() => void>;
  disposed: boolean;
  /** The event channel is live. Failed attempts stay false so a refresh retries. */
  subscribed: boolean;
  subscribing: boolean;
}

async function refreshSnapshot(
  state: PipelineState,
  deps: PipelineDeps,
  initial: boolean,
): Promise<void> {
  if (!deps.desktop) {
    deps.setError({
      code: "desktop_runtime",
      message: "The local engine is only available in the desktop shell.",
      detail: "Run bun run tauri:dev to start the Tauri shell.",
    });
    deps.setLoading(false);
    return;
  }

  if (state.refreshing) {
    // Coalesce concurrent callers, but do not let an older in-flight snapshot
    // satisfy a newer event. Wait for the one follow-up queued by this request:
    // a caller that just saved must not resolve on a snapshot captured before
    // its save, while a later unrelated refresh must not extend its wait.
    state.refreshPending = true;
    await new Promise<void>((resolve) => {
      state.waiters.push(resolve);
    });
    return;
  }

  if (initial) {
    deps.setLoading(true);
  }

  const task = (async () => {
    try {
      const next = mergeChatBuffers(deps.chatBuffers, await getStateSnapshot());
      if (state.disposed) {
        return;
      }
      if (next.snapshot_version < state.currentSnapshotVersion) {
        // A response captured before the latest chat event must not roll
        // delivered/failed messages back to sending.
        return;
      }
      deps.setSnapshot(next);
      pruneChatBuffers(deps.chatBuffers, next);
      state.expectedSeq = Math.max(state.expectedSeq, next.seq);
      state.currentSnapshotVersion = Math.max(state.currentSnapshotVersion, next.snapshot_version);
      deps.setError(null);
      // A failed initial events_subscribe used to be terminal: retry only
      // refreshed the snapshot and never subscribed again. Every successful
      // refresh now makes sure a channel exists.
      if (!state.subscribed && !state.subscribing) {
        void subscribeOnce(state, deps);
      }
    } catch (cause) {
      if (!state.disposed) {
        deps.setError(toFailure(cause));
      }
    } finally {
      if (!state.disposed) {
        deps.setLoading(false);
      }
    }
  })();
  state.refreshing = task;

  try {
    await task;
  } finally {
    state.refreshing = null;
  }

  if (state.disposed) {
    for (const resolve of state.waiters.splice(0)) resolve();
    return;
  }
  if (state.refreshPending) {
    state.refreshPending = false;
    const waiters = state.waiters.splice(0);
    const next = refreshSnapshot(state, deps, false);
    if (waiters.length > 0) {
      // Resolve only the callers that were waiting for this queued refresh;
      // any waiter added while it runs belongs to the next refresh. Release
      // them even if a setter throws, so they cannot hang on a rejection.
      const release = () => {
        for (const resolve of waiters) resolve();
      };
      void next.then(release, release);
    }
  }
}

function dispatchEvent(state: PipelineState, deps: PipelineDeps, envelope: AppEventEnvelope) {
  if (state.disposed || envelope.seq <= state.expectedSeq) {
    return;
  }

  deps.setLastEvent(envelope);
  deps.setEventCount((count) => count + 1);

  if (envelope.event.category === "shell") {
    // Native chrome cannot navigate the WebView, so it asks the UI to.
    deps.setShellRequest(envelope.event.data);
    state.expectedSeq = Math.max(state.expectedSeq, envelope.seq);
    state.currentSnapshotVersion = Math.max(
      state.currentSnapshotVersion,
      envelope.snapshot_version,
    );
    return;
  }

  if (envelope.event.category === "clipboard") {
    applyClipboardEvent(deps.clipboardStore, envelope.event.data);
    if (envelope.seq > state.expectedSeq + 1) {
      void refreshSnapshot(state, deps, false);
    }
    state.expectedSeq = Math.max(state.expectedSeq, envelope.seq);
    state.currentSnapshotVersion = Math.max(
      state.currentSnapshotVersion,
      envelope.snapshot_version,
    );
    return;
  }

  if (envelope.event.category === "chat") {
    applyChatEvent(deps.chatStore, envelope.event.data);
    // Chat events carry the complete delta for the transcript. Applying them
    // directly avoids a snapshot round trip for every message and, importantly,
    // avoids an older in-flight snapshot overwriting a newer delivered/failed
    // state. A real gap still reconciles non-chat state.
    if (envelope.seq > state.expectedSeq + 1) {
      void refreshSnapshot(state, deps, false);
    }
    state.expectedSeq = Math.max(state.expectedSeq, envelope.seq);
    state.currentSnapshotVersion = Math.max(
      state.currentSnapshotVersion,
      envelope.snapshot_version,
    );
    return;
  }

  if (envelope.event.category === "transfer") {
    applyTransferEvent(deps.transferStore, envelope.event.data);
    // A transfer event carries the complete delta for one record. Applying it
    // directly avoids a snapshot round trip per throttled progress tick.
    if (envelope.seq > state.expectedSeq + 1) {
      void refreshSnapshot(state, deps, false);
    }
    state.expectedSeq = Math.max(state.expectedSeq, envelope.seq);
    state.currentSnapshotVersion = Math.max(
      state.currentSnapshotVersion,
      envelope.snapshot_version,
    );
    return;
  }

  if (envelope.event.category === "pairing") {
    applyPairingEvent(deps.pairingStore, envelope.event.data);
  } else if (
    envelope.event.category === "peer" ||
    envelope.event.category === "trust" ||
    (envelope.event.category === "engine" && envelope.event.data.type === "network_changed")
  ) {
    void refreshSnapshot(state, deps, false);
  }

  if (
    state.currentSnapshotVersion === 0 ||
    envelope.snapshot_version !== state.currentSnapshotVersion ||
    envelope.seq !== state.expectedSeq + 1
  ) {
    // A gap or version change means incremental state is no longer trusted.
    // Rebuild from state_snapshot before accepting more events.
    void refreshSnapshot(state, deps, false);
    return;
  }

  state.expectedSeq = envelope.seq;
}

async function subscribeOnce(state: PipelineState, deps: PipelineDeps) {
  // A cleanup can land between the caller's check and this call; registering a
  // channel after dispose would leak a subscription nothing will drop.
  if (state.disposed || state.subscribed || state.subscribing) {
    return;
  }
  state.subscribing = true;
  try {
    const info = await subscribeEvents((envelope) => dispatchEvent(state, deps, envelope));
    if (state.disposed) {
      return;
    }
    state.subscribed = true;
    if (info.seq > state.expectedSeq || info.snapshot_version !== state.currentSnapshotVersion) {
      await refreshSnapshot(state, deps, false);
    }
  } catch (cause) {
    if (!state.disposed) {
      deps.setError(toFailure(cause));
    }
  } finally {
    state.subscribing = false;
  }
}

/**
 * The snapshot/event loop: one refresh at a time, coalesced, and an event
 * dispatcher that applies each category's delta and reconciles on a gap.
 */
export function createEventPipeline(deps: PipelineDeps): EventPipeline {
  const state: PipelineState = {
    expectedSeq: 0,
    currentSnapshotVersion: 0,
    refreshing: null,
    refreshPending: false,
    waiters: [],
    disposed: false,
    subscribed: false,
    subscribing: false,
  };

  return {
    refresh: (initial) => refreshSnapshot(state, deps, initial),
    handleEvent: (envelope) => dispatchEvent(state, deps, envelope),
    subscribe: () => subscribeOnce(state, deps),
    dispose: () => {
      state.disposed = true;
    },
  };
}
