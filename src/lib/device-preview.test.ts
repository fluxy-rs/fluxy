import { describe, expect, it } from "vitest";
import { buildPreviews } from "./device-preview";
import { makeTransfer } from "../test/fixtures";
import type { ChatConversationView } from "../bindings";

function conversation(deviceId: string, lastAt: number, last = "hello"): ChatConversationView {
  return {
    device_id: deviceId,
    name: deviceId,
    platform: "windows",
    online: true,
    session_state: "connected",
    last_message: last,
    last_at_ms: lastAt,
  } as ChatConversationView;
}

const label = (name: string) => "file:" + name;

describe("device previews", () => {
  it("shows the last text when no file is newer", () => {
    const previews = buildPreviews([conversation("a", 10, "hi there")], [], label);
    expect(previews.get("a")).toEqual({ label: "hi there", at: 10, file: false, textAt: 10 });
  });

  it("shows the newest file when it came after the text", () => {
    const previews = buildPreviews(
      [conversation("a", 10)],
      [
        makeTransfer({
          transfer_id: "old",
          device_id: "a",
          file_name: "old.bin",
          created_at_ms: 5,
        }),
        makeTransfer({
          transfer_id: "new",
          device_id: "a",
          file_name: "new.bin",
          created_at_ms: 20,
        }),
      ],
      label,
    );
    // The newest transfer wins, not the first one in the list.
    expect(previews.get("a")).toEqual({
      label: "file:new.bin",
      at: 20,
      file: true,
      textAt: 10,
    });
  });

  it("keeps the text when the file is older", () => {
    const previews = buildPreviews(
      [conversation("a", 30, "still newest")],
      [makeTransfer({ transfer_id: "f", device_id: "a", created_at_ms: 5 })],
      label,
    );
    expect(previews.get("a")?.label).toBe("still newest");
    expect(previews.get("a")?.file).toBe(false);
  });

  it("keeps devices apart in one pass", () => {
    const previews = buildPreviews(
      [conversation("a", 10), conversation("b", 20, "b text")],
      [makeTransfer({ transfer_id: "f", device_id: "a", created_at_ms: 15 })],
      label,
    );
    expect(previews.get("a")?.file).toBe(true);
    expect(previews.get("b")).toEqual({ label: "b text", at: 20, file: false, textAt: 20 });
  });
});
