import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { toast } from "../../ui";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardPane } from "./ClipboardPane";

afterEach(() => {
  vi.restoreAllMocks();
});

function renderPane(share = makeShare()) {
  const success = vi.spyOn(toast, "success").mockReturnValue("toast-success");
  const info = vi.spyOn(toast, "info").mockReturnValue("toast-info");
  const engine = createMockEngine({
    snapshot: () => makeSnapshot(),
    shareClipboard: vi.fn(async () => share),
  });
  renderWithEngine(() => <ClipboardPane />, engine);
  return { engine, success, info };
}

async function sendToPeer() {
  await settle();
  const section = screen.getByRole("region", { name: "发送当前剪贴板" });
  fireEvent.click(within(section).getByRole("button", { name: /Peer One/ }));
}

describe("ClipboardPane", () => {
  it("adds a hint toast when a sent share has a hidden sensitive preview", async () => {
    const { engine, success, info } = renderPane(
      makeShare({
        direction: "sent",
        preview: "sk-••••••Xy9z",
        raw_preview: "sk-secret-Xy9z",
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
      }),
    );

    await sendToPeer();

    await waitFor(() => expect(engine.shareClipboard).toHaveBeenCalledWith("peer-1"));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已向 Peer One 发送剪贴板邀约。"));
    expect(info).toHaveBeenCalledWith("敏感内容预览已隐藏。");
  });

  it("does not add the hint for a normal share", async () => {
    const { engine, success, info } = renderPane(makeShare());

    await sendToPeer();

    await waitFor(() => expect(engine.shareClipboard).toHaveBeenCalledWith("peer-1"));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已向 Peer One 发送剪贴板邀约。"));
    expect(info).not.toHaveBeenCalled();
  });
});
