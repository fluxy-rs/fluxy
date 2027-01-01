import { fireEvent, screen } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardIncoming } from "./ClipboardIncoming";

describe("ClipboardIncoming", () => {
  it("keeps the card controls while rendering the sensitive preview", () => {
    const share = makeShare({
      device_id: "peer-1",
      preview: "sk-••••••Xy9z",
      raw_preview: "sk-secret-Xy9z",
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
      expires_at_ms: Date.now() + 30_000,
    });
    const onRespond = vi.fn();
    const engine = createMockEngine({ snapshot: () => makeSnapshot() });
    renderWithEngine(
      () => (
        <ClipboardIncoming
          incoming={[share]}
          pending={null}
          secondsLeft={() => 30}
          onRespond={onRespond}
        />
      ),
      engine,
    );

    expect(screen.getByText("敏感内容 · API key")).toBeInTheDocument();
    expect(screen.getByText("sk-••••••Xy9z")).toBeInTheDocument();
    expect(screen.queryByText("sk-secret-Xy9z")).not.toBeInTheDocument();
    expect(screen.getByText("30 秒后失效")).toBeInTheDocument();
    expect(screen.getByText("Peer One")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "拒绝" }));
    expect(onRespond).toHaveBeenCalledWith(share, false);
    fireEvent.click(screen.getByRole("button", { name: "接收并写入" }));
    expect(onRespond).toHaveBeenCalledWith(share, true);
  });

  it("keeps an explicit reveal when the same offer changes state and object", async () => {
    const offered = makeShare({
      offer_id: "offer-persist",
      preview: "masked persist",
      raw_preview: "raw persist",
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
    });
    const [incoming, setIncoming] = createSignal([offered]);
    const engine = createMockEngine({ snapshot: () => makeSnapshot() });
    renderWithEngine(
      () => (
        <ClipboardIncoming
          incoming={incoming()}
          pending={null}
          secondsLeft={() => 30}
          onRespond={() => {}}
        />
      ),
      engine,
    );

    fireEvent.click(screen.getByRole("button", { name: "显示完整预览" }));
    expect(screen.getByText("raw persist")).toBeInTheDocument();

    // A command response or snapshot refresh replaces the share object and
    // moves its state forward; the row and its reveal must survive.
    setIncoming([makeShare({ ...offered, state: "accepted" })]);
    await settle();

    expect(screen.getByText("raw persist")).toBeInTheDocument();
    expect(screen.queryByText("masked persist")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "隐藏完整预览" })).toBeInTheDocument();

    setIncoming([]);
    await settle();

    expect(screen.queryByText("raw persist")).not.toBeInTheDocument();
    expect(screen.getByText("还没有收到剪贴板邀约。")).toBeInTheDocument();
  });
});
