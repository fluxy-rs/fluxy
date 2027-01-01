import type { Accessor, Setter } from "solid-js";

import type { AppEventEnvelope, AppSnapshot, ClipboardShareView } from "../../bindings";

type ClipboardEventData = Extract<AppEventEnvelope["event"], { category: "clipboard" }>["data"];

/** The signals the clipboard handlers write to; owned by EngineProvider. */
export interface ClipboardStore {
  setSnapshot: Setter<AppSnapshot | null>;
  snapshot: Accessor<AppSnapshot | null>;
  /** Re-read the snapshot when an event names a share this view has not seen. */
  refresh: () => void;
}

export function upsertClipboardShare(store: ClipboardStore, initial: ClipboardShareView) {
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    const shares = [...previous.clipboard.shares];
    const index = shares.findIndex((item) => item.offer_id === initial.offer_id);
    if (index >= 0) {
      const existing = shares[index];
      const terminal = (state: string) =>
        state === "applied" || state === "failed" || state === "rejected" || state === "expired";
      const stale =
        (terminal(existing.state) && !terminal(initial.state)) ||
        (initial.state === "offered" && existing.state !== "offered") ||
        (initial.state === "accepted" &&
          (existing.state === "sending" || terminal(existing.state)));
      // Command responses can race the session event that already moved
      // this share forward. Never roll a newer state backwards.
      shares[index] = stale
        ? {
            ...existing,
            preview: initial.preview,
            raw_preview: initial.raw_preview,
            sensitivity: initial.sensitivity,
            sensitivity_kinds: initial.sensitivity_kinds,
            content_redacted: initial.content_redacted,
            size_bytes: initial.size_bytes,
          }
        : { ...existing, ...initial };
    } else {
      shares.push(initial);
    }
    return { ...previous, clipboard: { ...previous.clipboard, shares } };
  });
}

export function patchClipboardShare(
  store: ClipboardStore,
  offerId: string,
  patch: Partial<ClipboardShareView>,
): boolean {
  let found = false;
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    const shares = previous.clipboard.shares.map((item) => {
      if (item.offer_id !== offerId) return item;
      found = true;
      return { ...item, ...patch };
    });
    return found ? { ...previous, clipboard: { ...previous.clipboard, shares } } : previous;
  });
  return found;
}

export function applyClipboardEvent(store: ClipboardStore, data: ClipboardEventData) {
  switch (data.type) {
    case "offered":
      upsertClipboardShare(store, {
        offer_id: data.offer_id,
        device_id: data.device_id,
        direction: "sent",
        state: "offered",
        preview: data.preview,
        raw_preview: data.raw_preview,
        sensitivity: data.sensitivity,
        sensitivity_kinds: data.sensitivity_kinds,
        content_redacted: data.content_redacted,
        size_bytes: data.size_bytes,
        created_at_ms: Date.now(),
        expires_at_ms: data.expires_at_ms,
        error_code: null,
        error_message: null,
      });
      break;
    case "offer_received":
      upsertClipboardShare(store, {
        offer_id: data.offer_id,
        device_id: data.device_id,
        direction: "received",
        state: "offered",
        preview: data.text_preview,
        raw_preview: data.raw_preview,
        sensitivity: data.sensitivity,
        sensitivity_kinds: data.sensitivity_kinds,
        content_redacted: data.content_redacted,
        size_bytes: data.size_bytes,
        created_at_ms: Date.now(),
        expires_at_ms: data.expires_at_ms,
        error_code: null,
        error_message: null,
      });
      break;
    case "updated":
      upsertClipboardShare(store, data.share);
      break;
    case "accepted": {
      const current = store
        .snapshot()
        ?.clipboard.shares.find((item) => item.offer_id === data.offer_id);
      patchClipboardShare(store, data.offer_id, {
        state: current?.direction === "sent" ? "sending" : "accepted",
      });
      break;
    }
    case "applied":
      if (!patchClipboardShare(store, data.offer_id, { state: "applied" })) {
        store.refresh();
      }
      break;
    case "apply_failed":
      if (
        !patchClipboardShare(store, data.offer_id, {
          state: "failed",
          error_code: data.code,
          error_message: data.message,
        })
      ) {
        store.refresh();
      }
      break;
    case "rejected":
      patchClipboardShare(store, data.offer_id, { state: "rejected" });
      break;
  }
}
