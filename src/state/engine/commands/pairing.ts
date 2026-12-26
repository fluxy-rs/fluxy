import {
  cancelPairing as cancelPairingCommand,
  confirmPairing as confirmPairingCommand,
  nearbyPeers as nearbyPeersCommand,
  pairManual as pairManualCommand,
  startPairing as startPairingCommand,
} from "../../../api/engine";
import type { NearbyPeerView } from "../../../bindings";
import { toFailure } from "../failure";
import type { PairingStore } from "../pairing";
import type { PairingChallenge } from "../types";

export interface PairingCommands {
  pairStart: (deviceId: string) => Promise<void>;
  pairConfirm: () => Promise<void>;
  pairCancel: () => Promise<void>;
  pairManual: (address: string, fingerprint: string) => Promise<PairingChallenge>;
  nearbyPeers: () => Promise<NearbyPeerView[]>;
  clearPairingNotice: () => void;
}

export function createPairingCommands(store: PairingStore): PairingCommands {
  return {
    async pairStart(deviceId) {
      store.setPairingError(null);
      store.setPairingNotice(null);
      store.setPairingBusy(true);
      try {
        await startPairingCommand(deviceId);
      } catch (cause) {
        store.setPairingError(toFailure(cause));
      } finally {
        // The SAS arrives as an event. Until it does, both buttons used to stay
        // disabled, so a peer that went quiet left a dialog nothing could close.
        store.setPairingBusy(false);
      }
    },
    async pairConfirm() {
      const current = store.pairing();
      if (!current) return;
      store.setPairingBusy(true);
      store.setPairingError(null);
      try {
        await confirmPairingCommand(current.challenge_id, true);
      } catch (cause) {
        // A failed/cancelled event may already have cleared this challenge.
        // Its stale confirmation error must not turn into a second toast.
        if (store.pairing()?.challenge_id === current.challenge_id) {
          store.setPairingError(toFailure(cause));
        }
      } finally {
        store.setPairingBusy(false);
      }
    },
    async pairCancel() {
      const current = store.pairing();
      store.clearTimer();
      store.setPairing(null);
      store.setPairingBusy(false);
      store.setPairingError(null);
      if (!current) return;
      try {
        await cancelPairingCommand(current.challenge_id);
      } catch (cause) {
        store.setPairingError(toFailure(cause));
      }
    },
    pairManual: async (address, fingerprint) => {
      const view = await pairManualCommand(address, fingerprint);
      // The typed view carries the challenge; the SAS arrives with the event.
      return {
        challenge_id: view.challenge_id,
        peer_device_id: view.peer_device_id,
        peer_name: view.peer_name,
        peer_platform: "",
        direction: view.direction,
        sas: "",
        expires_at_ms: 0,
      };
    },
    nearbyPeers: () => nearbyPeersCommand(),
    clearPairingNotice: () => store.setPairingNotice(null),
  };
}
