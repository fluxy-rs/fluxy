import { createSignal, flush } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { AppSnapshot, ClipboardEvent } from "../../bindings";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { applyClipboardEvent, upsertClipboardShare, type ClipboardStore } from "./clipboard";

function createStore(initial: AppSnapshot | null) {
  const [snapshot, setSnapshot] = createSignal(initial);
  const store: ClipboardStore = {
    snapshot,
    setSnapshot,
    refresh: vi.fn(),
  };
  return { store, snapshot };
}

describe("clipboard events", () => {
  it("creates a sent share with the sensitivity metadata from an offered event", () => {
    const { store, snapshot } = createStore(makeSnapshot());
    const event: Extract<ClipboardEvent, { type: "offered" }> = {
      type: "offered",
      offer_id: "offer-sent",
      device_id: "peer-1",
      preview: "sk-••••••Xy9z",
      raw_preview: "sk-secret-Xy9z",
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
      content_redacted: false,
      size_bytes: 42,
      expires_at_ms: 999,
    };

    applyClipboardEvent(store, event);
    flush();

    expect(snapshot()!.clipboard.shares[0]).toMatchObject({
      offer_id: "offer-sent",
      direction: "sent",
      state: "offered",
      preview: "sk-••••••Xy9z",
      raw_preview: "sk-secret-Xy9z",
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
      content_redacted: false,
      size_bytes: 42,
    });
  });

  it("creates a received share from an offer_received event", () => {
    const { store, snapshot } = createStore(makeSnapshot());
    const event: Extract<ClipboardEvent, { type: "offer_received" }> = {
      type: "offer_received",
      offer_id: "offer-received",
      device_id: "peer-1",
      text_preview: "[验证码已隐藏，6 位]",
      raw_preview: null,
      sensitivity: "ephemeral",
      sensitivity_kinds: ["otp"],
      content_redacted: true,
      size_bytes: 12,
      expires_at_ms: 999,
    };

    applyClipboardEvent(store, event);
    flush();

    expect(snapshot()!.clipboard.shares[0]).toMatchObject({
      offer_id: "offer-received",
      direction: "received",
      state: "offered",
      preview: "[验证码已隐藏，6 位]",
      raw_preview: null,
      sensitivity: "ephemeral",
      sensitivity_kinds: ["otp"],
      content_redacted: true,
      size_bytes: 12,
    });
  });

  it("keeps the advanced state while merging display metadata from a stale update", () => {
    const existing = makeShare({
      offer_id: "offer-1",
      direction: "sent",
      state: "applied",
      preview: "old masked",
      raw_preview: "old raw",
      sensitivity: "normal",
      sensitivity_kinds: [],
      content_redacted: false,
      size_bytes: 10,
    });
    const { store, snapshot } = createStore(makeSnapshot({ clipboard: { shares: [existing] } }));

    upsertClipboardShare(
      store,
      makeShare({
        offer_id: "offer-1",
        direction: "sent",
        state: "offered",
        preview: "new masked",
        raw_preview: null,
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
        content_redacted: true,
        size_bytes: 20,
      }),
    );
    flush();

    expect(snapshot()!.clipboard.shares[0]).toMatchObject({
      state: "applied",
      preview: "new masked",
      raw_preview: null,
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
      content_redacted: true,
      size_bytes: 20,
    });
  });

  it("applies an updated event to an existing share", () => {
    const existing = makeShare({
      offer_id: "offer-updated",
      preview: "plain words",
      raw_preview: null,
      sensitivity: "normal",
      sensitivity_kinds: [],
    });
    const { store, snapshot } = createStore(makeSnapshot({ clipboard: { shares: [existing] } }));
    const updated = makeShare({
      ...existing,
      preview: "[••••••••]",
      raw_preview: "plain words",
      sensitivity: "secret",
      sensitivity_kinds: ["custom"],
    });

    applyClipboardEvent(store, { type: "updated", share: updated });
    flush();

    expect(snapshot()!.clipboard.shares[0]).toMatchObject({
      offer_id: "offer-updated",
      state: "offered",
      preview: "[••••••••]",
      raw_preview: "plain words",
      sensitivity: "secret",
      sensitivity_kinds: ["custom"],
    });
  });
});
