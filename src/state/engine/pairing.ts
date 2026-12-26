import type { Accessor, Setter } from "solid-js";

import type { AppEventEnvelope } from "../../bindings";
import type { EngineFailure, PairingChallenge, PairingNotice } from "./types";

type PairingEventData = Extract<AppEventEnvelope["event"], { category: "pairing" }>["data"];

/** The signals and helpers the pairing handlers need; owned by EngineProvider. */
export interface PairingStore {
  pairing: Accessor<PairingChallenge | null>;
  setPairing: Setter<PairingChallenge | null>;
  setPairingBusy: Setter<boolean>;
  setPairingError: Setter<EngineFailure | null>;
  setPairingNotice: Setter<PairingNotice | null>;
  clearTimer: () => void;
  /** Arm the expiry timer; the provider owns the handle so it can clear it. */
  armTimer: (delayMs: number, fire: () => void) => void;
  refresh: () => void;
  cancel: (challengeId: string) => void;
}

export function applyPairingEvent(store: PairingStore, data: PairingEventData) {
  switch (data.type) {
    case "sas_ready": {
      store.clearTimer();
      store.setPairing({
        challenge_id: data.challenge_id,
        peer_device_id: data.peer_device_id,
        peer_name: data.peer_name,
        peer_platform: data.peer_platform,
        direction: data.direction,
        sas: data.sas,
        expires_at_ms: data.expires_at_ms,
      });
      store.setPairingBusy(false);
      store.setPairingError(null);
      const delay = Math.max(0, data.expires_at_ms - Date.now()) + 100;
      store.armTimer(delay, () => {
        const current = store.pairing();
        if (current?.challenge_id === data.challenge_id) {
          store.cancel(data.challenge_id);
          store.setPairing(null);
          store.setPairingNotice({ kind: "failed", code: "pairing_expired", message: "" });
        }
      });
      break;
    }
    case "succeeded": {
      store.clearTimer();
      store.setPairing(null);
      store.setPairingBusy(false);
      store.setPairingError(null);
      store.setPairingNotice({ kind: "succeeded", device_name: data.device_name });
      store.refresh();
      break;
    }
    case "failed": {
      store.clearTimer();
      store.setPairing(null);
      store.setPairingBusy(false);
      store.setPairingError(null);
      store.setPairingNotice({ kind: "failed", code: data.code, message: data.message });
      store.refresh();
      break;
    }
    case "cancelled": {
      store.clearTimer();
      store.setPairing(null);
      store.setPairingBusy(false);
      store.setPairingError(null);
      break;
    }
  }
}
