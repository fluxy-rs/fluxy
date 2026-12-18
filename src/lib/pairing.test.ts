import { describe, expect, it } from "vitest";
import { parsePairingPayload } from "./pairing";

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
    expect(parsePairingPayload(code({ id: "" }))).toBeNull();
  });
});
