import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { ChatMessageView } from "../../bindings";
import { makeConversation, makeMessage, makePeer, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { ConversationPane } from "./ConversationPane";

/**
 * A text message's desktop menu is a vertical @neut/ui ContextMenu at the
 * pointer; the shared long-press MessageActions panel stays for touch (and for
 * the web/mobile shells where the desktop menu is disabled).
 */
function renderConversation(options: { message?: ChatMessageView; mobile?: boolean } = {}) {
  const peer = makePeer();
  const message =
    options.message ?? makeMessage({ direction: "received", text: "Hello from them" });
  const snapshot = makeSnapshot({
    peers: [peer],
    chat: { conversations: [makeConversation()], messages: [message] },
    transfers: [],
  });
  const engine = createMockEngine({
    snapshot: () => snapshot,
    mobile: () => options.mobile ?? false,
  });
  renderWithEngine(
    () => <ConversationPane peer={peer} onAttach={() => {}} onSendClipboard={() => {}} />,
    engine,
  );
  return engine;
}

async function openTextMenu(text = "Hello from them") {
  fireEvent.contextMenu(screen.getByText(text));
  return await screen.findByRole("menuitem", { name: "复制" });
}

describe("TextBubbleMenu", () => {
  it("opens a vertical desktop menu on right-click with every text action", async () => {
    renderConversation();
    await openTextMenu();

    expect(screen.getByRole("menuitem", { name: "复制" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "转发" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "选择文本" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "删除" })).toBeInTheDocument();
    // The floating long-press panel is not opened by a mouse right-click.
    expect(screen.queryByRole("menu", { name: "消息操作" })).toBeNull();
  });

  it("copies the message text from the desktop menu", async () => {
    const writeText = vi.fn(async () => {});
    const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    try {
      renderConversation({ message: makeMessage({ text: "copy this text" }) });
      await openTextMenu("copy this text");
      fireEvent.click(screen.getByRole("menuitem", { name: "复制" }));
      await waitFor(() => expect(writeText).toHaveBeenCalledWith("copy this text"));
    } finally {
      if (original) Object.defineProperty(navigator, "clipboard", original);
      else delete (navigator as { clipboard?: unknown }).clipboard;
    }
  });

  it("opens the forward picker from the desktop menu", async () => {
    renderConversation();
    await openTextMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "转发" }));

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("转发给谁？")).toBeInTheDocument();
  });

  it("turns the message selectable when Select text is chosen", async () => {
    renderConversation();
    await openTextMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "选择文本" }));

    await waitFor(() => {
      const bubble = document.querySelector('[data-message-id="message-1"]');
      expect(bubble).toHaveClass("select-text");
    });
  });

  it("hides the message when Delete is chosen", async () => {
    renderConversation();
    await openTextMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "删除" }));

    await waitFor(() => expect(screen.queryByText("Hello from them")).toBeNull());
  });

  it("keeps the long-press menu when the desktop menu is disabled", async () => {
    renderConversation({ mobile: true });

    fireEvent.contextMenu(screen.getByText("Hello from them"));

    expect(await screen.findByRole("menu", { name: "消息操作" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "复制" })).toBeInTheDocument();
  });

  it("opens only the desktop menu on a desktop touch long press", async () => {
    vi.useFakeTimers();
    renderConversation();
    fireEvent.pointerDown(screen.getByText("Hello from them"), {
      pointerType: "touch",
      clientX: 10,
      clientY: 20,
    });
    await vi.advanceTimersByTimeAsync(600);
    flush();

    expect(screen.queryByRole("menu", { name: "消息操作" })).toBeNull();
    expect(screen.getAllByRole("menu")).toHaveLength(1);
    expect(screen.getByRole("menuitem", { name: "选择文本" })).toBeInTheDocument();
  });

  it("keeps the long-press MessageActions panel on a phone", async () => {
    vi.useFakeTimers();
    renderConversation({ mobile: true });
    fireEvent.pointerDown(screen.getByText("Hello from them"), {
      pointerType: "touch",
      clientX: 10,
      clientY: 20,
    });
    await vi.advanceTimersByTimeAsync(600);
    flush();

    expect(screen.getByRole("menu", { name: "消息操作" })).toBeInTheDocument();
    expect(screen.getAllByRole("menu")).toHaveLength(1);
  });
});
