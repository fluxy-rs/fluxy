import type { TransferSummary } from "../bindings";

/**
 * The state groups the transfer UI keeps asking about.
 *
 * They live here rather than in a component because three surfaces - the spine's
 * progress line, a file card in a conversation, and the device sheet - all have
 * to agree on what "in flight" means, and they used to disagree: the rail badge
 * counted an offer as running, the card did not, and a paused transfer appeared
 * as neither.
 */
export const RUNNING_STATES = new Set(["preparing", "transferring"]);
export const QUEUED_STATES = new Set(["queued"]);
/** Stopped, and waiting on the user before it can continue. */
export const WAITING_STATES = new Set(["offered", "interrupted", "paused"]);
export const FAILED_STATES = new Set(["failed"]);
export const DONE_STATES = new Set(["completed"]);
export const CANCELLED_STATES = new Set(["cancelled"]);

export type TransferTally = {
  /** Moving right now. */
  running: number;
  /** Accepted, waiting for a slot. */
  queued: number;
  /** Needs the user: an offer, a checkpoint nobody continued, a pause. */
  waiting: number;
  failed: number;
  completed: number;
  /**
   * Everything unfinished - moving, queued, or waiting on a decision.
   *
   * This is what the navigation badge counts, because a badge answers "is
   * anything here for me", and an interrupted transfer is exactly that.
   */
  active: number;
  /**
   * Will advance without the user doing anything.
   *
   * Distinct from `active` on purpose. The spine's progress line used to treat
   * the two as the same number, so a stalled transfer rendered as "moving, 0%":
   * a claim of motion, at no progress, for something that was not moving.
   */
  moving: number;
  /** Stopped and waiting for a decision: resume, accept, or dismiss. */
  attention: number;
  bytesDone: number;
  bytesTotal: number;
  percent: number;
};

/** One number per question the UI asks about a set of transfers. */
export function tally(transfers: readonly TransferSummary[]): TransferTally {
  let running = 0;
  let queued = 0;
  let waiting = 0;
  let failed = 0;
  let completed = 0;
  let bytesDone = 0;
  let bytesTotal = 0;

  for (const transfer of transfers) {
    if (RUNNING_STATES.has(transfer.state)) {
      running += 1;
      bytesDone += transfer.bytes_done;
      bytesTotal += transfer.bytes_total;
    } else if (QUEUED_STATES.has(transfer.state)) {
      queued += 1;
      bytesTotal += transfer.bytes_total;
    } else if (WAITING_STATES.has(transfer.state)) {
      waiting += 1;
      // An interrupted transfer has partial bytes on disk. Leaving them out is
      // what made a 58%-complete transfer - and every resumed one - read 0%.
      bytesDone += transfer.bytes_done;
      bytesTotal += transfer.bytes_total;
    } else if (FAILED_STATES.has(transfer.state)) {
      failed += 1;
    } else if (DONE_STATES.has(transfer.state)) {
      completed += 1;
    }
  }

  return {
    running,
    queued,
    waiting,
    failed,
    completed,
    active: running + queued + waiting,
    moving: running + queued,
    attention: waiting + failed,
    bytesDone,
    bytesTotal,
    // A queue with nothing moving but bytes pending is at 0, not at 100: the bar
    // reports progress through the bytes, not through the paperwork.
    percent: bytesTotal > 0 ? Math.min(100, Math.round((bytesDone / bytesTotal) * 100)) : 0,
  };
}

export type TransferSummaryState = TransferTally & {
  /// The conversation worth opening to watch the busiest stream.
  focusDeviceId: string | null;
};

/**
 * The one shell-level summary derived from the transfer list. It is computed
 * once in the engine provider and shared by the rail, footer, and tab bar,
 * rather than rebuilding three equal memos over the whole list.
 */
export function summarizeTransfers(transfers: readonly TransferSummary[]): TransferSummaryState {
  const totals = tally(transfers);
  const active = transfers
    .filter((transfer) => totals.active > 0 && transfer.bytes_per_second > 0)
    .sort((a, b) => b.bytes_per_second - a.bytes_per_second)[0];
  return {
    ...totals,
    focusDeviceId:
      active?.device_id ??
      transfers.find(
        (transfer) =>
          totals.active > 0 &&
          (RUNNING_STATES.has(transfer.state) ||
            QUEUED_STATES.has(transfer.state) ||
            WAITING_STATES.has(transfer.state)),
      )?.device_id ??
      null,
  };
}

/** Transfers for one device: what a conversation owns. */
export function forDevice(
  transfers: readonly TransferSummary[],
  deviceId: string,
): TransferSummary[] {
  return transfers
    .filter((transfer) => transfer.device_id === deviceId)
    .sort((a, b) => b.created_at_ms - a.created_at_ms);
}

/** Newest activity first is the only ordering a live list can honestly use. */
export function sortByRecency(transfers: readonly TransferSummary[]): TransferSummary[] {
  return [...transfers].sort((a, b) => b.updated_at_ms - a.updated_at_ms);
}

/**
 * Fold a command's batch response into the list in one pass.
 *
 * Starting a folder used to call the single-record update once per file, and
 * each call rebuilt the whole array and the whole snapshot. A 500-file folder
 * meant 500 copies averaging 250 elements before the first byte moved.
 */
export function mergeTransferBatch(
  current: readonly TransferSummary[],
  incoming: readonly TransferSummary[],
): TransferSummary[] {
  if (incoming.length === 0) return current as TransferSummary[];
  const updates = new Map(incoming.map((transfer) => [transfer.transfer_id, transfer]));
  const merged = current.map((transfer) => {
    const update = updates.get(transfer.transfer_id);
    if (!update) return transfer;
    updates.delete(transfer.transfer_id);
    // A command response captured before the event that already moved this
    // row on must not roll it back: an accept that raced the last chunk used
    // to put a completed transfer back to queued, at zero bytes, with no
    // further event coming to correct it.
    if (update.updated_at_ms < transfer.updated_at_ms) return transfer;
    return { ...transfer, ...update };
  });
  // Whatever the response named and the list did not hold is new; it goes on
  // top, which is where the one-at-a-time version put it.
  const added = incoming.filter((transfer) => updates.has(transfer.transfer_id));
  return added.length === 0 ? merged : [...added, ...merged];
}
