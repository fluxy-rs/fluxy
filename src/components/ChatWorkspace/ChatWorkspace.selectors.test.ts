import { describe, expect, it } from "vitest";

import type { ChatMessageView, TransferSummary } from "../../bindings";
import { buildTimeline, type TimelineCache } from "./ChatWorkspace.selectors";

const peer = "peer-1";

function message(id: string, at: number, text = "hi"): ChatMessageView {
  return {
    message_id: id,
    device_id: peer,
    direction: "sent",
    text,
    state: "delivered",
    created_at_ms: at,
    sequence: 0,
    copy_hint: false,
    error_code: null,
    error_message: null,
    retryable: false,
  };
}

function transfer(id: string, at: number, done: number, device = peer): TransferSummary {
  return {
    transfer_id: id,
    device_id: device,
    device_name: "Peer",
    direction: "send",
    state: "transferring",
    file_name: "report.bin",
    bytes_total: 100,
    bytes_done: done,
    bytes_per_second: 0,
    total_files: 1,
    error_code: null,
    error_code_number: null,
    error_message: null,
    retryable: false,
    created_at_ms: at,
    updated_at_ms: at,
    batch_id: null,
    batch_root: null,
    relative_path: null,
  };
}

describe("buildTimeline", () => {
  it("returns the previous array when no record changed", () => {
    const cache: TimelineCache = new Map();
    const messages = [message("m1", 1)];
    const transfers = [transfer("t1", 2, 0)];
    const first = buildTimeline(messages, transfers, peer, cache);
    const second = buildTimeline(messages, transfers, peer, cache, first);
    expect(second).toBe(first);
  });

  it("rebuilds only the row whose record changed", () => {
    const cache: TimelineCache = new Map();
    const messages = [message("m1", 1)];
    const transfers = [transfer("t1", 2, 0)];
    const first = buildTimeline(messages, transfers, peer, cache);
    const moved = [{ ...transfers[0], bytes_done: 50 }];
    const second = buildTimeline(messages, moved, peer, cache, first);
    expect(second).not.toBe(first);
    expect(second[0]).toBe(first[0]);
    expect(second[1]).not.toBe(first[1]);
    expect(second[1].kind === "file" && second[1].transfer.bytes_done).toBe(50);
  });

  it("ignores a transfer that belongs to another device", () => {
    const cache: TimelineCache = new Map();
    const messages = [message("m1", 1)];
    const t1 = transfer("t1", 2, 0);
    const first = buildTimeline(messages, [t1], peer, cache);
    const second = buildTimeline(
      messages,
      [t1, transfer("t9", 3, 0, "peer-2")],
      peer,
      cache,
      first,
    );
    expect(second).toBe(first);
  });

  it("drops entries whose record disappeared", () => {
    const cache: TimelineCache = new Map();
    const m1 = message("m1", 1);
    const first = buildTimeline([m1], [], peer, cache);
    const second = buildTimeline([], [], peer, cache, first);
    expect(second).toEqual([]);
    // The same record object returns: only the pruned cache can explain a
    // fresh entry, so this fails if pruning stops.
    const third = buildTimeline([m1], [], peer, cache);
    expect(third[0]).not.toBe(first[0]);
  });
});
