import { fireEvent, screen } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { describe, expect, it } from "vitest";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardHistory } from "./ClipboardHistory";

describe("ClipboardHistory", () => {
  it("hides pending received offers and shows the remaining shares masked", () => {
    const shares = [
      makeShare({
        offer_id: "received-pending",
        direction: "received",
        state: "offered",
        preview: "pending preview",
        sensitivity: "secret",
        sensitivity_kinds: ["otp"],
      }),
      makeShare({
        offer_id: "received-applied",
        direction: "received",
        state: "applied",
        preview: "masked applied",
        raw_preview: "raw applied",
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
      }),
      makeShare({
        offer_id: "sent-redacted",
        direction: "sent",
        state: "applied",
        preview: "masked sent",
        sensitivity: "personal",
        sensitivity_kinds: ["bank_card"],
        content_redacted: true,
      }),
    ];
    const engine = createMockEngine({
      snapshot: () => makeSnapshot({ clipboard: { shares } }),
    });
    renderWithEngine(() => <ClipboardHistory />, engine);

    expect(screen.queryByText("pending preview")).not.toBeInTheDocument();
    expect(screen.getByText("masked applied")).toBeInTheDocument();
    expect(screen.queryByText("raw applied")).not.toBeInTheDocument();
    expect(screen.getByText("敏感内容 · API key")).toBeInTheDocument();
    expect(screen.getByText("masked sent")).toBeInTheDocument();
    expect(screen.getByText("敏感内容 · 银行卡")).toBeInTheDocument();
    expect(screen.getByText("发送方已脱敏，只能查看遮蔽后的文本。")).toBeInTheDocument();
  });

  it("keeps an explicit reveal when a snapshot refresh replaces the share object", async () => {
    const base = makeShare({
      offer_id: "offer-history-persist",
      direction: "sent",
      state: "offered",
      preview: "masked history",
      raw_preview: "raw history",
      sensitivity: "secret",
      sensitivity_kinds: ["api_key"],
    });
    const [snapshot, setSnapshot] = createSignal(makeSnapshot({ clipboard: { shares: [base] } }));
    renderWithEngine(() => <ClipboardHistory />, createMockEngine({ snapshot }));

    fireEvent.click(screen.getByRole("button", { name: "显示完整预览" }));
    expect(screen.getByText("raw history")).toBeInTheDocument();

    setSnapshot(
      makeSnapshot({ clipboard: { shares: [makeShare({ ...base, state: "applied" })] } }),
    );
    await settle();

    expect(screen.getByText("raw history")).toBeInTheDocument();
    expect(screen.queryByText("masked history")).not.toBeInTheDocument();
  });
});
