import { fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { createRouter, memoryHistory } from "@solidjs/router";
import { describe, expect, it, vi } from "vitest";
import { AppShell } from "../components/AppShell";
import { DevicesPage } from "../pages/DevicesPage";
import { I18nProvider } from "../i18n";
import { ThemeProvider } from "../theme";
import { MockEngineProvider, createMockEngine } from "./mock-engine";
import { makeMessage, makePeer, makeRegisteredFile, makeSnapshot, makeTransfer } from "./fixtures";
import type { EngineContextValue } from "../state/engine";

/**
 * The shape of the device section.
 *
 * Two things here are the product, not the implementation: a conversation is
 * the subject of the pane (there is no tab strip choosing between "messages"
 * and "files"), and a file lives inside that conversation rather than on a page
 * of its own. Both were asked for after the first attempt split them apart, so
 * they are pinned by a test rather than by a comment.
 */
function renderAt(engine: Partial<EngineContextValue>, path: string) {
  const mock = createMockEngine(engine);
  const Router = createRouter({
    routes: [
      { path: "/devices", component: DevicesPage },
      { path: "/devices/:deviceId", component: DevicesPage },
    ],
    history: memoryHistory(path),
  });
  return render(() => (
    <ThemeProvider>
      <I18nProvider>
        <MockEngineProvider engine={mock}>
          <Router>{(props) => <AppShell>{props.children}</AppShell>}</Router>
        </MockEngineProvider>
      </I18nProvider>
    </ThemeProvider>
  ));
}

function snapshotWithMessages() {
  return makeSnapshot({
    peers: [
      makePeer({ device_id: "peer-1", name: "Peer One", trusted: true, online: true }),
      makePeer({ device_id: "peer-2", name: "Peer Two", trusted: true, online: true }),
    ],
    chat: {
      conversations: [
        {
          device_id: "peer-1",
          name: "Peer One",
          platform: "windows",
          online: true,
          session_state: "connected",
          last_message: "hello there",
          last_at_ms: 1_792_650_000_000,
        },
      ],
      messages: [makeMessage({ device_id: "peer-1", text: "hello there" })],
    },
    transfers: [
      makeTransfer({
        transfer_id: "file-1",
        device_id: "peer-1",
        file_name: "report.bin",
        state: "completed",
        direction: "receive",
      }),
    ],
  });
}

describe("device section", () => {
  it("keeps text and files in one conversation, with no tab strip", async () => {
    renderAt({ snapshot: snapshotWithMessages }, "/devices/peer-1");

    // The file card and the sentence are both in the thread.
    expect(await screen.findAllByText("hello there")).not.toHaveLength(0);
    expect(screen.getAllByText(/report.bin/)).not.toHaveLength(0);
    // And there is no second way to look at them.
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument();
  });

  it("has no transfers section: a file belongs to a conversation", async () => {
    renderAt({ snapshot: snapshotWithMessages }, "/devices/peer-1");
    const nav = await screen.findByRole("navigation", { name: "主导航" });
    expect(within(nav).queryByTitle("正在传输、已经完成和失败的传输")).not.toBeInTheDocument();
    expect(within(nav).queryByText("传输")).not.toBeInTheDocument();
  });

  it("opens the device sheet instead of a details tab", async () => {
    renderAt({ snapshot: snapshotWithMessages }, "/devices/peer-1");
    fireEvent.click(await screen.findByLabelText("设备信息"));
    // The sheet carries the per-device policy, which used to be a tab of its own.
    expect(await screen.findByText("接收剪贴板")).toBeInTheDocument();
    expect(screen.getByText("设备标识")).toBeInTheDocument();
  });

  it("marks the open conversation and lists the others", async () => {
    renderAt({ snapshot: snapshotWithMessages }, "/devices/peer-1");
    expect(await screen.findByRole("link", { name: /Peer One/ })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("link", { name: /Peer Two/ })).toBeInTheDocument();
  });

  it("shows the local network only at the bottom of the device list", async () => {
    renderAt({ snapshot: snapshotWithMessages }, "/devices/peer-1");

    const triggers = await screen.findAllByRole("button", {
      name: "切换网络接口：Ethernet · 192.168.1.20",
    });
    expect(triggers).toHaveLength(1);

    // The conversation must not repeat the trigger on compact screens.
    expect(document.querySelector('[data-slot="conversation-network"]')).toBeNull();
    fireEvent.click(triggers[0]);
    expect(await screen.findByRole("dialog")).toHaveTextContent("网络接口");
  });

  it("sends every file picked on Android", async () => {
    const picked = [
      makeRegisteredFile({ file_id: "file-a", name: "one.txt" }),
      makeRegisteredFile({ file_id: "file-b", name: "two.txt" }),
    ];
    const pickSourceFiles = vi.fn(async () => picked);
    const pickFiles = vi.fn(async () => []);
    const startTransfers = vi.fn(async () => [makeTransfer()]);
    const base = snapshotWithMessages();
    renderAt(
      {
        snapshot: () => ({ ...base, status: { ...base.status, platform: "android" } }),
        mobile: () => true,
        pickSourceFiles,
        pickFiles,
        startTransfers,
      },
      "/devices/peer-1",
    );

    fireEvent.click(await screen.findByRole("button", { name: "发送文件" }));

    await waitFor(() =>
      expect(startTransfers).toHaveBeenCalledWith("peer-1", ["file-a", "file-b"]),
    );
    expect(pickSourceFiles).toHaveBeenCalledTimes(1);
    expect(pickFiles).not.toHaveBeenCalled();
  });
});
