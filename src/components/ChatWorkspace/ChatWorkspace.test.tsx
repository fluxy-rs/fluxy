import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { ChatWorkspace } from "./ChatWorkspace";
import { menuAnchorFrom } from "./ChatWorkspace.utils";
import { makeConversation, makeMessage, makeSnapshot, makeTransfer } from "../../test/fixtures";
import { toast } from "../../ui";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";

describe("menuAnchorFrom", () => {
  it("hangs the menu from the message box, not the node the cursor hit", () => {
    // A right click lands on a paragraph inside a long bubble; anchoring there
    // put the panel across the message instead of above it.
    const message = {
      getBoundingClientRect: () => ({ left: 100, top: 200, width: 300, height: 400 }),
    };
    const target = { closest: () => message } as unknown as HTMLElement;

    expect(menuAnchorFrom(target, { x: 120, y: 380 })).toEqual({
      x: 100,
      y: 200,
      width: 300,
      height: 400,
    });
  });

  it("falls back to the press point when no message is involved", () => {
    const target = {
      closest: () => null,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 0, height: 0 }),
    } as unknown as HTMLElement;

    expect(menuAnchorFrom(target, { x: 10, y: 20 })).toEqual({
      x: 10,
      y: 20,
      width: 0,
      height: 0,
    });
  });
});

describe("ChatWorkspace", () => {
  it("lets one message be selected after the menu asks for it", async () => {
    const snapshot = makeSnapshot({
      chat: {
        conversations: [makeConversation()],
        messages: [makeMessage({ text: "hello there" })],
      },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);
    const bubble = screen.getByText("hello there");

    vi.useFakeTimers();
    fireEvent.pointerDown(bubble, { pointerType: "touch", clientX: 10, clientY: 10 });
    vi.advanceTimersByTime(500);
    vi.useRealTimers();

    fireEvent.click(await screen.findByRole("menuitem", { name: "选择文本" }));

    const host = bubble.closest("[data-message-id]");
    expect(host?.classList.contains("select-text")).toBe(true);
  });

  it("opens the message menu on a right click", async () => {
    const snapshot = makeSnapshot({
      chat: {
        conversations: [makeConversation()],
        messages: [makeMessage({ text: "hello there" })],
      },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);
    fireEvent.contextMenu(screen.getByText("hello there"), { button: 2 });

    expect(await screen.findByRole("menuitem", { name: "复制" })).toBeInTheDocument();
  });

  it("offers the file actions on a completed transfer", async () => {
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [makeTransfer({ state: "completed" })],
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);
    fireEvent.contextMenu(screen.getByText("report.bin"));

    expect(await screen.findByRole("menuitem", { name: "显示传输详情" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "在目录中显示" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "删除此文件" })).toBeInTheDocument();
  });

  it("keeps a long preview to one line so the list cannot scroll sideways", () => {
    // A file name has no break opportunities, so an untruncated preview widened
    // the conversation column and the list grew a horizontal scrollbar. jsdom
    // does no layout, so this pins the classes that make the CSS truncate.
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [
        makeTransfer({
          state: "completed",
          file_name: "screenshot_20261208_171203_com.thep0y.fluxy_extra_long_name.png",
        }),
      ],
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);

    // The same name appears twice: once in the conversation list, once on the
    // file card. The list is the one this bug was about, and "会话列表" labels
    // both it and the message viewport, so go through the aside.
    const list = document.querySelector('aside[aria-label="会话列表"]');
    expect(list).not.toBeNull();
    const preview = within(list as HTMLElement).getByText(/screenshot_20261208/);
    expect(preview.className).toContain("truncate");
    // The column itself must be allowed to shrink, or truncate has nothing to
    // truncate against.
    expect(preview.parentElement?.className).toContain("min-w-0");
  });

  it("shows no menu while a file is still moving", () => {
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [makeTransfer({ state: "transferring" })],
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);
    fireEvent.contextMenu(screen.getByText("report.bin"));

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("shows the rate next to the progress of a moving transfer", () => {
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [makeTransfer({ state: "transferring", bytes_per_second: 12 * 1024 * 1024 })],
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    const { container } = renderWithEngine(() => <ChatWorkspace />, engine);

    expect(container.textContent).toContain("12.0 MB/s");
  });

  it("opens the conversation the route names, not the first one", () => {
    const snapshot = makeSnapshot({
      chat: {
        conversations: [
          makeConversation(),
          makeConversation({ device_id: "peer-2", name: "Peer Two" }),
        ],
        messages: [],
      },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    const onSelect = vi.fn();
    renderWithEngine(() => <ChatWorkspace selectedId="peer-2" onSelect={onSelect} />, engine);

    expect(screen.getByRole("heading", { name: "Peer Two" })).toBeInTheDocument();
    // Mounting used to select the first conversation, which navigated the
    // route away from the device the URL named.
    expect(onSelect).not.toHaveBeenCalled();
  });

  it("asks for the install permission instead of quoting the plugin", async () => {
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [makeTransfer({ direction: "receive", state: "completed" })],
    });
    const engine = createMockEngine({
      snapshot: () => snapshot,
      openReceivedTransfer: vi.fn(async () => {
        throw new Error("install_permission_required");
      }),
    });
    const reported = vi.spyOn(toast, "error").mockImplementation(() => "");

    renderWithEngine(() => <ChatWorkspace />, engine);
    fireEvent.click(screen.getByText("report.bin"));

    await waitFor(() =>
      expect(reported).toHaveBeenCalledWith(
        "先在系统设置里允许 Fluxy 安装应用，然后再点一次这个文件。",
      ),
    );
    reported.mockRestore();
  });

  it("says why a received file could not be opened", async () => {
    const snapshot = makeSnapshot({
      chat: { conversations: [makeConversation()], messages: [] },
      transfers: [makeTransfer({ direction: "receive", state: "completed" })],
    });
    const engine = createMockEngine({
      snapshot: () => snapshot,
      openReceivedTransfer: vi.fn(async () => {
        throw new Error("the received file is gone");
      }),
    });
    const reported = vi.spyOn(toast, "error").mockImplementation(() => "");

    renderWithEngine(() => <ChatWorkspace />, engine);
    fireEvent.click(screen.getByText("report.bin"));

    await waitFor(() =>
      expect(reported).toHaveBeenCalledWith("无法打开文件：the received file is gone"),
    );
    reported.mockRestore();
  });

  it("renders the first conversation and its messages", () => {
    const snapshot = makeSnapshot({
      chat: {
        conversations: [makeConversation()],
        messages: [
          makeMessage({ message_id: "sent-1", text: "Hello" }),
          makeMessage({
            message_id: "received-1",
            direction: "received",
            state: "received",
            text: "Hi there",
          }),
        ],
      },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);

    expect(screen.getByRole("heading", { name: "Peer One" })).toBeInTheDocument();
    expect(screen.getByText("Hello")).toBeInTheDocument();
    expect(screen.getByText("Hi there")).toBeInTheDocument();
    expect(screen.getByLabelText("输入消息")).toBeInTheDocument();
  });

  it("sends a trimmed draft and clears the composer", async () => {
    const engine = createMockEngine({
      snapshot: () => makeSnapshot(),
      sendChat: vi.fn(async () => makeMessage({ text: "New message" })),
    });

    renderWithEngine(() => <ChatWorkspace />, engine);

    const textarea = screen.getByLabelText("输入消息");
    fireEvent.input(textarea, { target: { value: "  New message  " } });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => expect(engine.sendChat).toHaveBeenCalledWith("peer-1", "New message"));
    await waitFor(() => expect(textarea).toHaveValue(""));
  });

  it("sends on Enter and keeps Shift+Enter for a newline", async () => {
    const sendChat = vi.fn(async () => makeMessage());
    const engine = createMockEngine({
      snapshot: () => makeSnapshot(),
      sendChat,
    });

    renderWithEngine(() => <ChatWorkspace />, engine);
    const textarea = screen.getByLabelText("输入消息");

    fireEvent.input(textarea, { target: { value: "with shift" } });
    fireEvent.keyDown(textarea, { key: "Enter", shiftKey: true });
    expect(sendChat).not.toHaveBeenCalled();

    fireEvent.input(textarea, { target: { value: "send now" } });
    fireEvent.keyDown(textarea, { key: "Enter", shiftKey: false });
    await waitFor(() => expect(sendChat).toHaveBeenCalledWith("peer-1", "send now"));
  });

  it("keeps the draft and recovers the composer when sending fails", async () => {
    const sendChat = vi.fn(async () => {
      throw new Error("offline");
    });
    const engine = createMockEngine({
      snapshot: () => makeSnapshot(),
      sendChat,
    });

    renderWithEngine(() => <ChatWorkspace />, engine);
    const textarea = screen.getByLabelText("输入消息");

    fireEvent.input(textarea, { target: { value: "keep me" } });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => expect(sendChat).toHaveBeenCalledWith("peer-1", "keep me"));
    await waitFor(() => expect(textarea).toHaveValue("keep me"));
    // The label flips back from "sending" only after the rejected promise has
    // been handled, so waiting for it is the recovery assertion.
    await waitFor(() => expect(screen.getByRole("button", { name: "发送" })).toBeEnabled());
  });

  it("shows a failed message with its retry action", async () => {
    const retryChat = vi.fn(async () => makeMessage());
    const snapshot = makeSnapshot({
      chat: {
        conversations: [makeConversation()],
        messages: [
          makeMessage({
            message_id: "failed-1",
            state: "failed",
            error_code: "connection_lost",
            error_message: "socket closed",
            retryable: true,
            text: "Lost message",
          }),
        ],
      },
    });
    const engine = createMockEngine({
      snapshot: () => snapshot,
      retryChat,
    });

    renderWithEngine(() => <ChatWorkspace />, engine);

    expect(screen.getByText("连接已断开，消息未送达；可以重试。")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "重试发送给 Peer One 的消息" }));
    await waitFor(() => expect(retryChat).toHaveBeenCalledWith("peer-1", "failed-1"));
  });

  it("replaces the composer with an offline hint", () => {
    const snapshot = makeSnapshot({
      peers: [],
      chat: {
        conversations: [makeConversation({ online: false, session_state: "idle" })],
        messages: [],
      },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <ChatWorkspace />, engine);

    expect(screen.queryByLabelText("输入消息")).not.toBeInTheDocument();
    expect(
      screen.getByText("设备当前离线。等它重新出现在局域网后即可继续聊天。"),
    ).toBeInTheDocument();
  });
});
