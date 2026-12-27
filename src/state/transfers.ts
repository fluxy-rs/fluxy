import { useEngine } from "./engine";
import type { TransferSummaryState } from "../lib/transfers";

/**
 * The numbers the shell shows while something is moving.
 *
 * There is no transfer page to point at any more: a transfer belongs to the
 * conversation that started it, and that is where it is paused, resumed or
 * retried. What the shell still needs is the one-line answer - is anything
 * moving, how far along, and where do I go to watch it - which is what this
 * returns.
 *
 * Two counts, because the shell asks two different questions:
 *
 *   - `active` drives the badge: "is there anything here for me". A stalled
 *     transfer counts, because the user has to do something about it.
 *   - `moving` drives the progress line: "is data flowing". A stalled transfer
 *     does not count, because the line would otherwise claim motion at 0%.
 */
export function useTransferSummary(): () => TransferSummaryState {
  return useEngine().transferSummary;
}
