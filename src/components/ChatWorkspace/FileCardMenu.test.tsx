import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import type { PeerSummary, TransferSummary } from "../../bindings";
import { makePeer, makeSnapshot, makeTransfer } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { ConversationPane } from "./ConversationPane";

/**
 * A file card's desktop menu is the @neut/ui ContextMenu.
 *
 * Its items are plain divs whose click is handled by Solid's delegated
 * listener. The menu is portaled, so if the event owner cannot walk back from
 * the item to the app root, the click arrives but no handler runs. Wrapping
 * ContextMenuContent in ContextMenuPortal did exactly that: two nested portals
 * and an owner that resolved to document.body. These cases pin every action
 * the menu offers so a menu that only opens is not mistaken for a working one.
 */
function renderConversation(
  options: { transfer?: TransferSummary; peers?: PeerSummary[]; peer?: PeerSummary } = {},
) {
  const peer = options.peer ?? makePeer();
  const snapshot = makeSnapshot({
    peers: options.peers ?? [peer],
    chat: { conversations: [], messages: [] },
    transfers: [options.transfer ?? makeTransfer({ state: "completed" })],
  });
  const engine = createMockEngine({ snapshot: () => snapshot });
  renderWithEngine(
    () => <ConversationPane peer={peer} onAttach={() => {}} onSendClipboard={() => {}} />,
    engine,
  );
  return engine;
}

async function openFileMenu() {
  fireEvent.contextMenu(screen.getByText("report.bin"));
  return await screen.findByRole("menuitem", { name: "在目录中显示" });
}

describe("FileCardMenu", () => {
  it("is reachable with the keyboard and opens the file menu", async () => {
    renderConversation();
    const trigger = screen.getByLabelText("文件操作");
    expect(trigger.tabIndex).toBe(0);
    expect(trigger.className).not.toContain("contents");
    fireEvent.keyDown(trigger, { key: "ContextMenu" });
    expect(await screen.findByRole("menuitem", { name: "在目录中显示" })).toBeInTheDocument();
  });

  it("reveals the file when its menu item is clicked", async () => {
    const engine = renderConversation();
    await openFileMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "在目录中显示" }));

    await waitFor(() => expect(engine.revealTransfer).toHaveBeenCalledWith("transfer-1"));
  });

  it("opens transfer details when its menu item is clicked", async () => {
    renderConversation();
    await openFileMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "显示传输详情" }));

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("传输详情")).toBeInTheDocument();
  });

  it("asks before deleting the file when its menu item is clicked", async () => {
    const engine = renderConversation();
    await openFileMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "删除此文件" }));

    expect(await screen.findByText("删除文件？")).toBeInTheDocument();
    expect(engine.deleteTransferFile).not.toHaveBeenCalled();
  });

  it("opens the forward picker when another target is available", async () => {
    const peer = makePeer();
    renderConversation({
      peer,
      peers: [peer, makePeer({ device_id: "peer-2", name: "Peer Two" })],
    });
    await openFileMenu();

    fireEvent.click(screen.getByRole("menuitem", { name: "转发给其他设备" }));

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("转发给谁？")).toBeInTheDocument();
  });
});
