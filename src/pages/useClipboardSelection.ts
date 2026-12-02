import { createEffect, type Accessor } from "solid-js";

/**
 * Keeps the clipboard page's selection honest.
 *
 * Two things move under the user: the peer list (a device goes offline, a new
 * one appears) and the pending shares (a share expires). Both are derived
 * state, so they run as effects that write signals in the apply phase - Solid 2
 * forbids writing from the tracking phase.
 */
export function useClipboardSelection(input: {
  onlineTrusted: Accessor<{ device_id: string }[]>;
  selectedId: Accessor<string | null>;
  setSelectedId: (id: string | null) => void;
  pendingIncoming: Accessor<{ expires_at_ms: number }[]>;
  now: Accessor<number>;
  refresh: () => void;
}) {
  createEffect(
    () => ({ online: input.onlineTrusted(), current: input.selectedId() }),
    ({ online, current }) => {
      if (online.length === 0) {
        if (current) input.setSelectedId(null);
        return;
      }
      if (!current || !online.some((peer) => peer.device_id === current)) {
        input.setSelectedId(online[0].device_id);
      }
    },
  );

  createEffect(
    () => input.pendingIncoming().some((share) => share.expires_at_ms <= input.now()),
    (expired) => {
      if (expired) input.refresh();
    },
  );
}
