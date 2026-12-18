import type { AppSnapshot } from "../bindings";

/**
 * What a pairing code carries.
 *
 * The fingerprint is included because the whole point of scanning is to pair
 * without waiting for discovery: the scanner gets an address and the key to
 * pin, connects, and both screens still compare a six-digit code before trust
 * is stored. A photographed code cannot establish trust on its own - the SAS
 * step cannot be skipped by whoever took the picture.
 */
export type PairingPayload = {
  v: 1;
  t: "fluxy-pair";
  id: string;
  name: string;
  addr: string;
  port: number;
  fp: string;
};

export function pairingPayload(snapshot: AppSnapshot | null): string {
  const status = snapshot?.status;
  if (!status) return "";
  const addr = snapshot?.network?.local_address ?? "";
  // Without an address there is nothing to connect to, and the scanner now
  // rejects such a code. The QR dialog already shows an "unavailable" state
  // for an empty payload, which is the honest answer.
  if (!addr.trim()) return "";
  // A link-local address arrives scoped as "fe80::1%Ethernet 2". The pairing
  // command takes "host:port" and then a SocketAddr, neither of which carries
  // that scope, so the code would connect nowhere - or, with a name that has a
  // space in it, be rejected by the parser as not ours. Show the unavailable
  // state instead of a code that cannot dial.
  if (/[\s%]/.test(addr)) return "";
  const payload: PairingPayload = {
    v: 1,
    t: "fluxy-pair",
    id: status.device_id,
    name: status.device_name,
    addr,
    port: status.listen_port,
    fp: status.identity_fingerprint,
  };
  return JSON.stringify(payload);
}

/** The BLAKE3 digest of the peer certificate DER, hex-encoded. */
const FINGERPRINT = /^[0-9a-f]{64}$/i;

/** Null when the code is not ours or is missing what pairing needs. */
export function parsePairingPayload(raw: string): PairingPayload | null {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const payload = value as Partial<PairingPayload>;
  if (payload.t !== "fluxy-pair") return null;
  // Everything below reaches the pairing command. A code from a photograph,
  // a stale build or another product must fail here with "not our code"
  // rather than three layers down with a parse error.
  if (typeof payload.id !== "string" || payload.id.length === 0) return null;
  if (typeof payload.fp !== "string" || !FINGERPRINT.test(payload.fp)) return null;
  if (typeof payload.addr !== "string" || payload.addr.trim().length === 0) return null;
  if (/\s/.test(payload.addr)) return null;
  const port = payload.port;
  if (typeof port !== "number" || !Number.isInteger(port) || port < 1 || port > 65535) {
    return null;
  }
  return {
    v: 1,
    t: "fluxy-pair",
    id: payload.id,
    name: payload.name ?? "",
    addr: payload.addr,
    port,
    fp: payload.fp,
  };
}
