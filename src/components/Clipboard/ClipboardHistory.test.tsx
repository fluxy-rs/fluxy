import { screen } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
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
});
