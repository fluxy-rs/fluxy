import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { toast } from "../../ui";
import { makeSettings, makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine, type MockEngineOptions } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardPane } from "./ClipboardPane";

afterEach(() => {
  vi.restoreAllMocks();
});

function renderPane(share = makeShare(), options: MockEngineOptions = {}) {
  const success = vi.spyOn(toast, "success").mockReturnValue("toast-success");
  const info = vi.spyOn(toast, "info").mockReturnValue("toast-info");
  const engine = createMockEngine({
    snapshot: () => makeSnapshot(),
    shareClipboard: vi.fn(async () => share),
    ...options,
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

  it("marks the current clipboard as sensitive and not sensitive", async () => {
    const { engine, success } = renderPane();
    await settle();
    const section = screen.getByRole("region", { name: "发送当前剪贴板" });

    fireEvent.click(within(section).getByRole("button", { name: "将当前剪贴板标为敏感" }));
    await waitFor(() => expect(engine.markClipboardCurrent).toHaveBeenCalledWith("sensitive"));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已将当前剪贴板文本标记为敏感。"));
    await waitFor(() =>
      expect(within(section).getByRole("button", { name: "将当前剪贴板标为不敏感" })).toBeEnabled(),
    );

    fireEvent.click(within(section).getByRole("button", { name: "将当前剪贴板标为不敏感" }));
    await waitFor(() => expect(engine.markClipboardCurrent).toHaveBeenCalledWith("not_sensitive"));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已将当前剪贴板文本标记为不敏感。"));
  });

  it("hides the current clipboard mark controls when detection is off", async () => {
    renderPane(makeShare(), {
      snapshot: () =>
        makeSnapshot({ settings: makeSettings({ clipboard_detect_sensitive: false }) }),
    });
    await settle();
    const section = screen.getByRole("region", { name: "发送当前剪贴板" });

    expect(
      within(section).queryByRole("button", { name: "将当前剪贴板标为敏感" }),
    ).not.toBeInTheDocument();
    expect(
      within(section).queryByRole("button", { name: "将当前剪贴板标为不敏感" }),
    ).not.toBeInTheDocument();
    expect(within(section).queryByText(/识别遗漏或误判/)).not.toBeInTheDocument();
  });

  it("toasts an error when marking the current clipboard fails", async () => {
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-error");
    renderPane(makeShare(), {
      markClipboardCurrent: vi.fn(async () => {
        throw new Error("clipboard empty");
      }),
    });
    await settle();
    const section = screen.getByRole("region", { name: "发送当前剪贴板" });

    fireEvent.click(within(section).getByRole("button", { name: "将当前剪贴板标为敏感" }));
    await waitFor(() => expect(error).toHaveBeenCalledWith("标记当前剪贴板失败：clipboard empty"));
  });

  it("disables the current clipboard mark controls while marking and ignores repeats", async () => {
    let release!: () => void;
    const pending = new Promise<void>((resolve) => {
      release = resolve;
    });
    const mark = vi.fn(() => pending);
    const { success } = renderPane(makeShare(), { markClipboardCurrent: mark });
    await settle();
    const section = screen.getByRole("region", { name: "发送当前剪贴板" });
    const sensitive = within(section).getByRole("button", {
      name: "将当前剪贴板标为敏感",
    });
    const notSensitive = within(section).getByRole("button", {
      name: "将当前剪贴板标为不敏感",
    });

    fireEvent.click(sensitive);
    expect(mark).toHaveBeenCalledTimes(1);
    expect(sensitive).toBeDisabled();
    expect(notSensitive).toBeDisabled();

    fireEvent.click(sensitive);
    fireEvent.click(notSensitive);
    expect(mark).toHaveBeenCalledTimes(1);

    release();
    await waitFor(() => expect(success).toHaveBeenCalledWith("已将当前剪贴板文本标记为敏感。"));
  });
});
