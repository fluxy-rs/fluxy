import type { AppEventEnvelope } from "../../bindings";

export type EngineFailure = {
  code: string;
  message: string;
  detail?: string;
  retryable?: boolean;
};

export type PairingChallenge = {
  challenge_id: string;
  peer_device_id: string;
  peer_name: string;
  peer_platform: string;
  direction: string;
  sas: string;
  expires_at_ms: number;
};

export type PairingNotice =
  | { kind: "succeeded"; device_name: string }
  | { kind: "failed"; code: string; message: string };

/** A navigation request raised by native chrome such as the tray. */
export type ShellRequest = Extract<AppEventEnvelope["event"], { category: "shell" }>["data"];
