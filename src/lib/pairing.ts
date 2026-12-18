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
  // No address, or one the pairing command cannot dial: the dialog already has
  // an "unavailable" state for an empty payload, which is the honest answer.
  if (!dialable(addr)) return "";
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

/**
 * An address the pairing command can dial.
 *
 * A link-local IPv6 address arrives scoped as "fe80::1%Ethernet 2". The command
 * takes "host:port" and then builds a SocketAddr, which drops that scope, and a
 * space also trips the parser. Neither side may produce or accept one.
 */
function dialable(addr: string): boolean {
  return addr.trim().length > 0 && !/[\s%]/.test(addr);
}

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
  if (typeof payload.addr !== "string" || !dialable(payload.addr)) return null;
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
