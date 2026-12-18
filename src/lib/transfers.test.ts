import { describe, expect, it } from "vitest";
import { mergeTransferBatch, tally } from "./transfers";
import { makeTransfer } from "../test/fixtures";

/**
 * What the two shell counts mean.
 *
 * The nav badge answers "is there anything here for me", so it counts work that
 * is moving *and* work stopped waiting on the user. The spine's progress line
 * answers "is data flowing", so it counts only the moving half. Conflating them
 * is what produced a badge reading "1" next to a progress line reading
 * "transferring, 0%", for a transfer that was in fact interrrupted at 58%.
 */
function make(state: string, done = 0, total = 100) {
  return makeTransfer({
    transfer_id: `t-${state}-${done}`,
    state: state as never,
    bytes_done: done,
    bytes_total: total,
  });
}

describe("transfer tally", () => {
  it("folds a batch response into the list with one pass", () => {
    const first = makeTransfer({ transfer_id: "a", state: "queued" as never });
    const second = makeTransfer({ transfer_id: "b", state: "queued" as never });
    const fresh = makeTransfer({ transfer_id: "c", state: "queued" as never });
    const merged = mergeTransferBatch(
      [first, second],
      [
        { ...first, state: "preparing" as never },
        { ...second, state: "preparing" as never },
        fresh,
      ],
    );

    // New rows land on top, the way the one-at-a-time unshift used to put them.
    expect(merged.map((transfer) => transfer.transfer_id)).toEqual(["c", "a", "b"]);
    expect(merged.find((transfer) => transfer.transfer_id === "a")?.state).toBe("preparing");
  });

  it("keeps the same list when a command answers with nothing", () => {
    const list = [makeTransfer({ transfer_id: "a" })];
    expect(mergeTransferBatch(list, [])).toBe(list);
  });

  it("does not mutate the list it was given", () => {
    const list = [makeTransfer({ transfer_id: "a", state: "queued" as never })];
    mergeTransferBatch(list, [{ ...list[0], state: "completed" as never }]);
    expect(list[0].state).toBe("queued");
  });

  it("ignores a response captured before the row it would overwrite", () => {
    const finished = makeTransfer({
      transfer_id: "a",
      state: "completed" as never,
      updated_at_ms: 200,
      bytes_done: 100,
    });
    const stale = makeTransfer({
      transfer_id: "a",
      state: "queued" as never,
      updated_at_ms: 100,
      bytes_done: 0,
    });
    const merged = mergeTransferBatch([finished], [stale]);
    expect(merged[0].state).toBe("completed");
    expect(merged[0].bytes_done).toBe(100);
  });

  it("counts an interrupted transfer as attention, not as motion", () => {
    const totals = tally([make("interrupted", 58, 100)]);
    expect(totals.active).toBe(1);
    expect(totals.moving).toBe(0);
    expect(totals.attention).toBe(1);
  });

  it("keeps the bytes a stalled transfer already has", () => {
    const totals = tally([make("interrupted", 58, 100)]);
    // The bug: partial bytes were dropped for waiting states, so a 58%
    // transfer read 0% - and every resumed transfer lost its progress bar.
    expect(totals.percent).toBe(58);
  });

  it("treats a paused transfer as stopped too", () => {
    const totals = tally([make("paused", 30, 100)]);
    expect(totals.moving).toBe(0);
    expect(totals.percent).toBe(30);
  });

  it("counts a running transfer as both active and moving", () => {
    const totals = tally([make("transferring", 20, 100)]);
    expect(totals.active).toBe(1);
    expect(totals.moving).toBe(1);
    expect(totals.attention).toBe(0);
  });

  it("counts a queued transfer as moving, because it starts by itself", () => {
    const totals = tally([make("queued", 0, 100)]);
    expect(totals.moving).toBe(1);
  });

  it("adds a mix of states without double counting", () => {
    const totals = tally([
      make("transferring", 50, 100),
      make("queued", 0, 100),
      make("interrupted", 10, 100),
      make("failed", 0, 100),
      make("completed", 100, 100),
    ]);
    expect(totals.active).toBe(3);
    expect(totals.moving).toBe(2);
    expect(totals.attention).toBe(2);
    // Only unfinished work is in the denominator: 50 + 0 + 10 of 300. A
    // finished file must not dilute the progress of the ones still running.
    expect(totals.percent).toBe(20);
  });

  it("is empty, and at zero, with nothing to report", () => {
    const totals = tally([]);
    expect(totals).toMatchObject({ active: 0, moving: 0, attention: 0, percent: 0 });
  });
});
