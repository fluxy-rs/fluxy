import { createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { TransferSummary } from "../bindings";
import { useI18n } from "../i18n";
import { useEngine } from "../state/engine";
import { toast } from "../ui";

/**
 * Whether the runtime answers this peer on its own.
 *
 * A device set to auto-accept, or one inheriting a global auto-accept, is
 * accepted the moment the offer lands. Prompting for it produced a dialog that
 * appeared and vanished on its own, which reads as a glitch and teaches people
 * to ignore the prompt.
 */
function answeredWithoutAsking(engine: ReturnType<typeof useEngine>, deviceId: string): boolean {
  const peer = engine.snapshot()?.peers.find((item) => item.device_id === deviceId);
  if (peer?.auto_accept === "auto") return true;
  if (peer?.auto_accept === "ask") return false;
  return engine.snapshot()?.settings.auto_accept_transfers === true;
}

/// The sender releases a whole gesture's offers together, but they can land a
/// few milliseconds apart. The first offer opens the prompt at once; later
/// arrivals wait out this window so the prompt settles on the whole gesture
/// instead of changing its files as the rest land.
const ARRIVAL_WINDOW_MS = 350;

/** Identifies a pending set independently of array identity or order. */
function offerKey(offers: TransferSummary[]): string {
  return offers
    .map((offer) => offer.transfer_id)
    .sort()
    .join(",");
}

/** The accept/reject prompt's visible offers and the answer handler. */
export function useIncomingOfferPrompt() {
  const engine = useEngine();
  const { t } = useI18n();

  const [pending, setPending] = createSignal(false);
  // Seed the visible list without tracking: the effect below is the subscription.
  const [incoming, setIncoming] = createSignal(untrack(() => engine.incomingOffers()));
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Whether a prompt is already up is tracked outside the signal: reading it
  // inside the effect would make the effect depend on its own write and spin.
  let shown = false;
  // The pending set last applied. Progress events replace the transfer row
  // about ten times a second, and each one re-runs the compute above; only a
  // real change to the offers may touch the arrival timer.
  let lastKey: string | null = null;
  // The latest pending set, so a window preserved across a removal still shows
  // the current offers rather than a list captured when it was armed.
  let latest: TransferSummary[] = [];

  function clearWindow() {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  function show(offers: TransferSummary[]) {
    setIncoming(offers);
    shown = offers.length > 0;
  }

  function armWindow() {
    clearWindow();
    timer = setTimeout(() => {
      timer = undefined;
      show(latest);
    }, ARRIVAL_WINDOW_MS);
  }

  createEffect(
    () =>
      engine.incomingOffers().filter((offer) => !answeredWithoutAsking(engine, offer.device_id)),
    (next) => {
      const key = offerKey(next);
      if (key === lastKey) return;
      lastKey = key;
      const previousIds = new Set(latest.map((offer) => offer.transfer_id));
      latest = next;
      if (next.length === 0) {
        clearWindow();
        show(next);
        return;
      }
      if (!shown && timer === undefined) {
        show(next);
        return;
      }
      // An offer that is no longer pending must leave the visible list at
      // once; keeping it clickable would let a second click answer it again.
      // Only a genuinely new offer restarts the window, so a removal-only
      // update preserves the deadline its waiting additions already have.
      const pendingIds = new Set(next.map((offer) => offer.transfer_id));
      // Apply is untracked; read the current visible list deliberately.
      const current = untrack(incoming);
      const remaining = current.filter((offer) => pendingIds.has(offer.transfer_id));
      if (remaining.length !== current.length) show(remaining);
      if (next.some((offer) => !previousIds.has(offer.transfer_id))) armWindow();
    },
  );
  onCleanup(clearWindow);

  const first = () => incoming()[0];
  const totalBytes = createMemo(() => incoming().reduce((sum, item) => sum + item.bytes_total, 0));
  const many = () => incoming().length > 1;

  async function respond(accepted: boolean) {
    const offers = incoming();
    if (offers.length === 0 || pending()) return;
    // Capture the batch size before awaiting: answering the offers closes the
    // prompt, so `incoming()` is empty by the time the toast is chosen.
    const batch = offers.length > 1;
    setPending(true);
    try {
      // Answer every offer: one failure must not leave the rest hanging.
      const results = await Promise.allSettled(
        offers.map((offer) => engine.respondTransfer(offer.transfer_id, accepted)),
      );
      const failure = results.find((result) => result.status === "rejected");
      if (failure?.status === "rejected") throw failure.reason;
      const key = accepted
        ? batch
          ? "transfers.acceptedMany"
          : "transfers.acceptedToast"
        : batch
          ? "transfers.rejectedMany"
          : "transfers.rejectedToast";
      toast.success(t(key, batch ? { count: offers.length } : { name: offers[0].file_name }));
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setPending(false);
    }
  }

  return { incoming, pending, first, totalBytes, many, respond };
}
