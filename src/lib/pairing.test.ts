import { describe, expect, it } from "vitest";
import { pairingPayload, parsePairingPayload } from "./pairing";
import { makeNetwork, makeSnapshot } from "../test/fixtures";

const FINGERPRINT = "ab".repeat(32);

function code(overrides: Record<string, unknown> = {}): string {
  return JSON.stringify({
    v: 1,
    t: "fluxy-pair",
    id: "6f1c1d52-2f5c-4c1e-9d0e-1a2b3c4d5e6f",
    name: "Laptop",
    addr: "192.168.1.20",
    port: 53000,
    fp: FINGERPRINT,
    ...overrides,
  });
}

describe("pairing payload", () => {
  it("accepts the code this app produces", () => {
    const snapshot = makeSnapshot();
    const parsed = parsePairingPayload(pairingPayload(snapshot));
    expect(parsed).not.toBeNull();
    expect(parsed?.port).toBe(snapshot.status.listen_port);
    expect(parsed?.fp).toBe(snapshot.status.identity_fingerprint);
    expect(parsed?.addr).toBe(snapshot.network.local_address);
  });

  it("does not produce a code without an address to connect to", () => {
    // The scanner rejects an address-less code, so the dialog must not show one.
    const snapshot = makeSnapshot({ network: { ...makeNetwork(), local_address: null } });
    expect(pairingPayload(snapshot)).toBe("");
  });

  it("does not produce a code for a scoped address the manual path drops", () => {
    // Link-local IPv6 arrives as "fe80::1%Ethernet 2". The pairing command takes
    // "host:port" and then a SocketAddr, neither of which carries the scope, so
    // the dial would fail (or the space would make the parser reject it).
    for (const local_address of ["fe80::1%Ethernet 2", "fe80::1%Wi-Fi"]) {
      const snapshot = makeSnapshot({ network: { ...makeNetwork(), local_address } });
      expect(pairingPayload(snapshot), local_address).toBe("");
    }
  });

  it("accepts a well-formed code", () => {
    expect(parsePairingPayload(code())).toEqual({
      v: 1,
      t: "fluxy-pair",
      id: "6f1c1d52-2f5c-4c1e-9d0e-1a2b3c4d5e6f",
      name: "Laptop",
      addr: "192.168.1.20",
      port: 53000,
      fp: FINGERPRINT,
    });
  });

  it("rejects another product's code", () => {
    expect(parsePairingPayload(code({ t: "other-pair" }))).toBeNull();
    expect(parsePairingPayload("not json")).toBeNull();
  });

  it("rejects a fingerprint that cannot be a key", () => {
    // The value is handed to the pinning layer, so a short or non-hex string
    // must never reach it.
    expect(parsePairingPayload(code({ fp: "abc" }))).toBeNull();
    expect(parsePairingPayload(code({ fp: "zz".repeat(32) }))).toBeNull();
    expect(parsePairingPayload(code({ fp: undefined }))).toBeNull();
  });

  it("rejects a port the network cannot use", () => {
    expect(parsePairingPayload(code({ port: 0 }))).toBeNull();
    expect(parsePairingPayload(code({ port: 70000 }))).toBeNull();
    expect(parsePairingPayload(code({ port: "53000" }))).toBeNull();
    expect(parsePairingPayload(code({ port: undefined }))).toBeNull();
  });

  it("rejects a code with nowhere to connect", () => {
    expect(parsePairingPayload(code({ addr: "" }))).toBeNull();
    expect(parsePairingPayload(code({ addr: "  " }))).toBeNull();
    expect(parsePairingPayload(code({ addr: "192.168.1.20 53000" }))).toBeNull();
    // A scoped address cannot survive the host:port form the command takes.
    expect(parsePairingPayload(code({ addr: "fe80::1%Wi-Fi" }))).toBeNull();
    expect(parsePairingPayload(code({ id: "" }))).toBeNull();
  });
});
