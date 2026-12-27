import { fireEvent, screen } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TransferSummary } from "../bindings";
import { pendingOffers } from "../lib/offers";
import { makeSnapshot, makeTransfer } from "../test/fixtures";
import { createMockEngine } from "../test/mock-engine";
import { renderWithEngine } from "../test/render";
import { toast } from "../ui";
import { IncomingOfferDialog } from "./IncomingOfferDialog";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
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

  it("drops an answered offer at once while the next arrival waits its window", async () => {
    vi.useFakeTimers();
    const first = incomingOffer({ transfer_id: "first" });
    const second = incomingOffer({
      transfer_id: "second",
      file_name: "second.bin",
      created_at_ms: first.created_at_ms + 1,
    });
    const [transfers, setTransfers] = createSignal<TransferSummary[]>([first]);
    let resolveAnswer!: () => void;
    const responded = new Promise<void>((resolve) => {
      resolveAnswer = resolve;
    });
    const respondTransfer = vi.fn(async (transferId: string): Promise<TransferSummary> => {
      await responded;
      const answered = { ...first, state: "queued" as const };
      setTransfers((current) =>
        current.map((item) => (item.transfer_id === transferId ? answered : item)),
      );
      return answered;
    });
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ transfers: transfers() }),
      transfers: () => transfers(),
      incomingOffers: () => pendingOffers(transfers()),
      respondTransfer,
    });

    renderWithEngine(() => <IncomingOfferDialog />, engine);
    fireEvent.click(screen.getByRole("button", { name: "接收" }));
    flush();

    // A new offer lands while the first answer is still in flight.
    setTransfers([first, second]);
    flush();
    expect(screen.getByRole("dialog")).not.toHaveTextContent("second.bin");

    // The answer comes back late in the window: the answered offer must
    // disappear immediately and must not restart the arrival timer.
    await vi.advanceTimersByTimeAsync(340);
    resolveAnswer();
    await vi.advanceTimersByTimeAsync(0);
    flush();
    expect(screen.queryByText("movie.bin")).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(9);
    flush();
    expect(screen.queryByText("second.bin")).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(1);
    flush();
    expect(screen.getByRole("dialog")).toHaveTextContent("second.bin");
  });

  it("keeps the arrival window when a new offer lands after the list empties", async () => {
    vi.useFakeTimers();
    const first = incomingOffer({ transfer_id: "first" });
    const second = incomingOffer({
      transfer_id: "second",
      file_name: "second.bin",
      created_at_ms: first.created_at_ms + 1,
    });
    const third = incomingOffer({
      transfer_id: "third",
      file_name: "third.bin",
      created_at_ms: first.created_at_ms + 2,
    });
    const [transfers, setTransfers] = createSignal<TransferSummary[]>([first]);
    let resolveAnswer!: () => void;
    const responded = new Promise<void>((resolve) => {
      resolveAnswer = resolve;
    });
    const respondTransfer = vi.fn(async (transferId: string): Promise<TransferSummary> => {
      await responded;
      const answered = { ...first, state: "queued" as const };
      setTransfers((current) =>
        current.map((item) => (item.transfer_id === transferId ? answered : item)),
      );
      return answered;
    });
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ transfers: transfers() }),
      transfers: () => transfers(),
      incomingOffers: () => pendingOffers(transfers()),
      respondTransfer,
    });

    renderWithEngine(() => <IncomingOfferDialog />, engine);
    fireEvent.click(screen.getByRole("button", { name: "接收" }));
    flush();

    // B arrives while A's answer is in flight; answering A empties the
    // visible list while B still waits out its arrival window.
    setTransfers([first, second]);
    flush();
    resolveAnswer();
    await vi.advanceTimersByTimeAsync(0);
    flush();

    // C of the same gesture lands before that window expires: it must not
    // bypass the window and open the prompt early with B+C.
    await vi.advanceTimersByTimeAsync(100);
    setTransfers([second, third]);
    flush();
    expect(screen.queryByText("second.bin")).not.toBeInTheDocument();
    expect(screen.queryByText("third.bin")).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(349);
    flush();
    expect(screen.queryByText("second.bin")).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(1);
    flush();
    expect(screen.getByRole("dialog")).toHaveTextContent("second.bin");
    expect(screen.getByRole("dialog")).toHaveTextContent("third.bin");
  });

  it("names a whole batch in the toast after the prompt closes", async () => {
    vi.useFakeTimers();
    const toastSuccess = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const first = incomingOffer({ transfer_id: "first" });
    const second = incomingOffer({ transfer_id: "second", file_name: "second.bin" });
    const [transfers, setTransfers] = createSignal<TransferSummary[]>([first, second]);
    const rows = new Map([
      [first.transfer_id, first],
      [second.transfer_id, second],
    ]);
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const respondTransfer = vi.fn(async (transferId: string): Promise<TransferSummary> => {
      const answered = { ...rows.get(transferId)!, state: "queued" as const };
      setTransfers((current) =>
        current.map((item) => (item.transfer_id === transferId ? answered : item)),
      );
      await gate;
      return answered;
    });
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ transfers: transfers() }),
      transfers: () => transfers(),
      incomingOffers: () => pendingOffers(transfers()),
      respondTransfer,
    });

    renderWithEngine(() => <IncomingOfferDialog />, engine);
    fireEvent.click(screen.getByRole("button", { name: "接收" }));
    flush();
    release();
    await vi.advanceTimersByTimeAsync(0);
    flush();

    expect(respondTransfer).toHaveBeenCalledTimes(2);
    expect(toastSuccess).toHaveBeenCalledWith("已接收 2 个文件");
  });

  it("holds the arrival window through progress ticks and equal-time offers", async () => {
    vi.useFakeTimers();
    const created = 1_000;
    const first = incomingOffer({ transfer_id: "first", created_at_ms: created });
    const second = incomingOffer({
      transfer_id: "second",
      file_name: "second.bin",
      created_at_ms: created,
    });
    const running = makeTransfer({
      transfer_id: "running",
      direction: "receive",
      state: "transferring",
      bytes_done: 0,
    });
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

    // Progress from another running transfer replaces the snapshot every
    // 100 ms, and two offers stamped in the same millisecond can swap order.
    // Neither may restart the 350 ms arrival window.
    for (let step = 1; step <= 3; step += 1) {
      setTransfers([
        { ...running, bytes_done: step * 100 },
        step % 2 === 0 ? first : second,
        step % 2 === 0 ? second : first,
      ]);
      flush();
      await vi.advanceTimersByTimeAsync(100);
      flush();
    }

    await vi.advanceTimersByTimeAsync(49);
    flush();
    expect(screen.getByRole("dialog")).not.toHaveTextContent("second.bin");

    await vi.advanceTimersByTimeAsync(1);
    flush();
    expect(screen.getByRole("dialog")).toHaveTextContent("second.bin");
  });
});
