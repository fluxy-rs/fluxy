import { createMemo, createSignal } from "solid-js";

import type { PeerSummary } from "../../bindings";
import { buildPreviews } from "../../lib/device-preview";
import { orderDevices } from "../../lib/device-order";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";

/** The list's readings: who is here, in which group, and what the filter keeps. */
export function useDeviceList() {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const [filter, setFilter] = createSignal("");

  const peers = createMemo<PeerSummary[]>(() => engine.snapshot()?.peers ?? []);

  // One pass for every row, not a filter and a sort per row.
  const previews = createMemo(() =>
    buildPreviews(engine.chatConversations(), engine.transfers(), (name) =>
      t("chat.lastFile", { name }),
    ),
  );

  const ordered = createMemo(() =>
    orderDevices(peers(), (id) => previews().get(id)?.textAt ?? 0, locale()).filter((peer) => {
      const needle = filter().trim().toLowerCase();
      if (!needle) return true;
      return (
        peer.name.toLowerCase().includes(needle) ||
        peer.platform.toLowerCase().includes(needle) ||
        (peer.model ?? "").toLowerCase().includes(needle)
      );
    }),
  );

  const trusted = () => ordered().filter((peer) => peer.trusted);
  const nearby = () => ordered().filter((peer) => !peer.trusted);
  const online = () => trusted().filter((peer) => peer.online).length;
  // Headline counts and the empty state describe the whole list, not how many
  // survive the search box. Filtering to zero used to say "no trusted devices"
  // and show a zero total, which read as "my pairing disappeared".
  const trustedTotal = () => peers().filter((peer) => peer.trusted).length;
  const nearbyTotal = () => peers().filter((peer) => !peer.trusted).length;
  const onlineTotal = () => peers().filter((peer) => peer.trusted && peer.online).length;

  return {
    filter,
    setFilter,
    previews,
    ordered,
    trusted,
    nearby,
    online,
    trustedTotal,
    nearbyTotal,
    onlineTotal,
  };
}
