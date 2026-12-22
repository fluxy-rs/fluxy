import {
  commands,
  type EngineStatusView,
  type NearbyPeerView,
  type PairingChallengeView,
} from "../bindings";
import { unwrap } from "./client";

export async function rotateIdentity(): Promise<EngineStatusView> {
  return unwrap(await commands.identityRotate());
}

export async function startPairing(deviceId: string): Promise<PairingChallengeView> {
  return unwrap(await commands.pairStart(deviceId));
}

export async function confirmPairing(challengeId: string, accepted: boolean): Promise<void> {
  unwrap(await commands.pairConfirm(challengeId, accepted));
}

export async function cancelPairing(challengeId: string): Promise<void> {
  unwrap(await commands.pairCancel(challengeId));
}

export async function removeTrust(deviceId: string): Promise<boolean> {
  return unwrap(await commands.trustRemove(deviceId));
}

/** Devices discovery has seen, paired or not. */
export async function nearbyPeers(): Promise<NearbyPeerView[]> {
  return (await commands.nearbyPeers()) ?? [];
}

/** Pair with an address and fingerprint the user typed. */
export async function pairManual(
  address: string,
  fingerprint: string,
): Promise<PairingChallengeView> {
  return unwrap(await commands.pairManual(address, fingerprint));
}
