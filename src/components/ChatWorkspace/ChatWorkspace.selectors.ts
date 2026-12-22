import type {
  ChatConversationView,
  ChatMessageView,
  PeerSummary,
  TransferSummary,
} from "../../bindings";
import type { useI18n } from "../../i18n";
import type { TimelineEntry } from "./ChatWorkspace.types";

type Translator = ReturnType<typeof useI18n>["t"];

/** Entries cached between rebuilds, keyed the same way the rows are. */
export type TimelineCache = Map<string, TimelineEntry>;

/**
 * Text and files in one stream, ordered by when they started.
 *
 * The two used to live on separate pages, which meant a conversation was
 * something you had to piece together from two screens. A message and the
 * file you sent with it are one exchange, so they belong in one list.
 */
export function buildTimeline(
  messages: ChatMessageView[],
  transfers: TransferSummary[],
  deviceId: string,
  cache: TimelineCache = new Map(),
  previous: TimelineEntry[] = [],
): TimelineEntry[] {
  const entries: TimelineEntry[] = [];
  const seen = new Set<string>();

  // Entries are reused whenever the record behind them is the same object.
  // Without that, a progress tick rebuilt the array with fresh entries and
  // Solid's keyed <For> tore down every row - including every Markdown body,
  // which then re-parsed itself up to ten times a second.
  const text = (message: ChatMessageView): TimelineEntry => {
    const key = "text:" + message.message_id;
    seen.add(key);
    const previous = cache.get(key);
    if (previous && previous.kind === "text" && previous.message === message) return previous;
    const entry: TimelineEntry = { kind: "text", at: message.created_at_ms, message };
    cache.set(key, entry);
    return entry;
  };
  const file = (transfer: TransferSummary): TimelineEntry => {
    const key = "file:" + transfer.transfer_id;
    seen.add(key);
    const previous = cache.get(key);
    if (previous && previous.kind === "file" && previous.transfer === transfer) return previous;
    const entry: TimelineEntry = { kind: "file", at: transfer.created_at_ms, transfer };
    cache.set(key, entry);
    return entry;
  };

  for (const message of messages) {
    if (message.device_id === deviceId) entries.push(text(message));
  }
  for (const transfer of transfers) {
    if (transfer.device_id === deviceId) entries.push(file(transfer));
  }
  for (const key of cache.keys()) {
    if (!seen.has(key)) cache.delete(key);
  }
  const sorted = entries.sort((a, b) => a.at - b.at);
  // Returning the previous array when every entry is the same object keeps the
  // keyed <For> from re-diffing a list that a progress tick for another device
  // (or an unrelated snapshot bump) did not change.
  if (
    sorted.length === previous.length &&
    sorted.every((entry, index) => entry === previous[index])
  ) {
    return previous;
  }
  return sorted;
}

/**
 * The last thing that happened with a peer, whether text or a file.
 *
 * A conversation list that only counts messages looks empty after a file send,
 * which is the one thing the other side is waiting on. Whichever happened
 * later wins.
 */
export function previewOf(
  conversations: ChatConversationView[],
  transfers: TransferSummary[],
  deviceId: string,
  t: Translator,
) {
  const peer = conversations.find((item) => item.device_id === deviceId);
  const textAt = peer?.last_at_ms ?? 0;
  const transfer = transfers
    .filter((item) => item.device_id === deviceId)
    .sort((a, b) => b.created_at_ms - a.created_at_ms)[0];
  if (transfer && transfer.created_at_ms > textAt) {
    return {
      label: t("chat.lastFile", { name: transfer.file_name }),
      at: transfer.created_at_ms,
      isFile: true,
    };
  }
  return { label: peer?.last_message ?? null, at: textAt, isFile: false };
}

/**
 * The live name of a peer, falling back to the one recorded at pairing.
 *
 * A conversation carries the name from the handshake, so a peer that renamed
 * itself afterwards keeps the old label here while the trusted-device list -
 * which reads the snapshot - is already correct.
 */
export function nameOf(peers: PeerSummary[], deviceId: string, fallback: string): string {
  const live = peers.find((peer) => peer.device_id === deviceId);
  return live?.name ?? fallback;
}

/// Every device a text can be forwarded to, including the one it came from:
/// quoting a message back to its author is a normal thing to want.
export function trustedPeers(peers: PeerSummary[]): PeerSummary[] {
  return peers.filter((peer) => peer.online && peer.trusted);
}

/// Devices a finished file can be forwarded to. The peer it already reached
/// is left out: sending it back is a plain re-send of the same file, which is
/// a different intention from forwarding a copy somewhere else.
export function forwardTargets(peers: PeerSummary[], transfer: TransferSummary): PeerSummary[] {
  return peers.filter(
    (peer) => peer.online && peer.trusted && peer.device_id !== transfer.device_id,
  );
}
/** A stable key for a row: a message and a file can never share one. */
export function timelineKey(entry: TimelineEntry): string {
  return entry.kind === "file"
    ? `file:${entry.transfer.transfer_id}`
    : `text:${entry.message.message_id}`;
}
