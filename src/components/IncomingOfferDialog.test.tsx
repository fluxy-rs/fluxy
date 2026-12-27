import { fireEvent, screen } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TransferSummary } from "../bindings";
import { pendingOffers } from "../lib/offers";
import { makeSnapshot, makeTransfer } from "../test/fixtures";
import { createMockEngine } from "../test/mock-engine";
import { renderWithEngine } from "../test/render";
import { IncomingOfferDialog } from "./IncomingOfferDialog";

afterEach(() => {
  vi.useRealTimers();
});

function incomingOffer(overrides: Partial<TransferSummary> = {}): TransferSummary {
  return makeTransfer({
    transfer_id: "incoming-1",
    direction: "receive",
    state: "offered",
    file_name: "movie.bin",
    bytes_done: 0,
    ...overrides,
  });
}

describe("IncomingOfferDialog", () => {
  it("closes on accept even while progress events keep replacing the snapshot", async () => {
    vi.useFakeTimers();
    const offered = incomingOffer();
    const [transfers, setTransfers] = createSignal<TransferSummary[]>([offered]);
    const respondTransfer = vi.fn(async (): Promise<TransferSummary> => {
      const queued = {
        ...offered,
        state: "queued" as const,
        updated_at_ms: offered.updated_at_ms + 1,
      };
      setTransfers([queued]);
      return queued;
    });
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ transfers: transfers() }),
      transfers: () => transfers(),
      incomingOffers: () => pendingOffers(transfers()),
      respondTransfer,
    });

    renderWithEngine(() => <IncomingOfferDialog />, engine);
    expect(screen.getByRole("dialog")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "接收" }));
    await vi.advanceTimersByTimeAsync(0);
    flush();

    expect(respondTransfer).toHaveBeenCalledTimes(1);

    // A running transfer replaces the row about ten times a second. Those
    // progress ticks must not bring the prompt back or delay its dismissal.
    const progress = async (step: number) => {
      setTransfers([
        {
          ...offered,
          state: "transferring",
          bytes_done: step * 100,
          updated_at_ms: offered.updated_at_ms + 1 + step,
        },
      ]);
      flush();
      await vi.advanceTimersByTimeAsync(100);
      flush();
    };

    for (let step = 1; step <= 3; step += 1) await progress(step);
    await vi.advanceTimersByTimeAsync(20);
    flush();

    // The dialog's 300 ms exit fallback has passed; the 350 ms arrival window
    // has not. Closing now proves the answer closed the prompt, not a timer.
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    for (let step = 4; step <= 10; step += 1) {
      await progress(step);
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    }
  });

  it("holds the arrival window so one gesture's offers share a prompt", async () => {
    vi.useFakeTimers();
    const first = incomingOffer({ transfer_id: "first" });
    const second = incomingOffer({ transfer_id: "second", file_name: "second.bin" });
    const [transfers, setTransfers] = createSignal<TransferSummary[]>([first]);
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ transfers: transfers() }),
      transfers: () => transfers(),
      incomingOffers: () => pendingOffers(transfers()),
    });

    renderWithEngine(() => <IncomingOfferDialog />, engine);
    expect(screen.getByRole("dialog")).not.toHaveTextContent("second.bin");

    setTransfers([first, second]);
    flush();
    await vi.advanceTimersByTimeAsync(349);
    flush();
    expect(screen.getByRole("dialog")).not.toHaveTextContent("second.bin");

    await vi.advanceTimersByTimeAsync(1);
    flush();
    expect(screen.getByRole("dialog")).toHaveTextContent("second.bin");
  });
});
