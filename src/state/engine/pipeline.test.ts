import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AppSnapshot } from "../../bindings";
import { makeSnapshot } from "../../test/fixtures";
import { getStateSnapshot } from "../../api/engine";
import { createEventPipeline, type PipelineDeps } from "./pipeline";

vi.mock(import("../../api/engine"), async (importOriginal) => {
  const actual = await importOriginal();
  return { ...actual, getStateSnapshot: vi.fn(), subscribeEvents: vi.fn() };
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

function deps(setSnapshot: PipelineDeps["setSnapshot"]): PipelineDeps {
  return {
    desktop: true,
    setSnapshot,
    setError: vi.fn() as unknown as PipelineDeps["setError"],
    setLoading: vi.fn() as unknown as PipelineDeps["setLoading"],
    setLastEvent: vi.fn() as unknown as PipelineDeps["setLastEvent"],
    setEventCount: vi.fn() as unknown as PipelineDeps["setEventCount"],
    setShellRequest: vi.fn() as unknown as PipelineDeps["setShellRequest"],
    chatBuffers: new Map(),
    transferStore: {} as PipelineDeps["transferStore"],
    chatStore: {} as PipelineDeps["chatStore"],
    clipboardStore: {} as PipelineDeps["clipboardStore"],
    pairingStore: {} as PipelineDeps["pairingStore"],
  };
}

describe("createEventPipeline refresh", () => {
  beforeEach(() => {
    vi.mocked(getStateSnapshot).mockReset();
  });

  it("waits for the queued post-save snapshot before resolving a coalesced refresh", async () => {
    const first = deferred<AppSnapshot>();
    const second = deferred<AppSnapshot>();
    vi.mocked(getStateSnapshot)
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    const setSnapshot = vi.fn();
    const pipeline = createEventPipeline(
      deps(setSnapshot as unknown as PipelineDeps["setSnapshot"]),
    );

    const initial = pipeline.refresh(false);
    let afterSaveSettled = false;
    const afterSave = pipeline.refresh(false).then(() => {
      afterSaveSettled = true;
    });

    first.resolve(makeSnapshot({ snapshot_version: 1 }));
    // A macrotask lets the pre-fix promise settle too; two microtasks were not
    // enough to distinguish the old (returning the in-flight promise) behavior.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(afterSaveSettled).toBe(false);
    expect(setSnapshot).toHaveBeenCalledTimes(1);

    second.resolve(makeSnapshot({ snapshot_version: 2 }));
    await Promise.all([initial, afterSave]);
    expect(afterSaveSettled).toBe(true);
    expect(setSnapshot).toHaveBeenCalledTimes(2);
    expect(getStateSnapshot).toHaveBeenCalledTimes(2);
    const calls = setSnapshot.mock.calls;
    const last = calls[calls.length - 1]?.[0] as AppSnapshot | undefined;
    expect(last?.snapshot_version).toBe(2);
  });

  it("does not extend a waiter's wait with a later caller's refresh", async () => {
    const first = deferred<AppSnapshot>();
    const second = deferred<AppSnapshot>();
    const third = deferred<AppSnapshot>();
    vi.mocked(getStateSnapshot)
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise)
      .mockReturnValueOnce(third.promise);
    const setSnapshot = vi.fn();
    const pipeline = createEventPipeline(
      deps(setSnapshot as unknown as PipelineDeps["setSnapshot"]),
    );

    const initial = pipeline.refresh(false);
    let afterSaveSettled = false;
    const afterSave = pipeline.refresh(false).then(() => {
      afterSaveSettled = true;
    });

    first.resolve(makeSnapshot({ snapshot_version: 1 }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    // The post-save fetch (second) is in flight; a later caller arrives.
    let laterSettled = false;
    const later = pipeline.refresh(false).then(() => {
      laterSettled = true;
    });

    second.resolve(makeSnapshot({ snapshot_version: 2 }));
    await afterSave;
    expect(afterSaveSettled).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(laterSettled).toBe(false);

    third.resolve(makeSnapshot({ snapshot_version: 3 }));
    await Promise.all([initial, later]);
    expect(laterSettled).toBe(true);
    expect(getStateSnapshot).toHaveBeenCalledTimes(3);
  });
});
