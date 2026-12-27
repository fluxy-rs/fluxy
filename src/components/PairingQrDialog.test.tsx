import { screen } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { PairingQrDialog } from "./PairingQrDialog";
import { makeSnapshot } from "../test/fixtures";
import { createMockEngine } from "../test/mock-engine";
import { renderWithEngine, settle } from "../test/render";

describe("PairingQrDialog", () => {
  it("sizes the QR SVG and shows a copyable fingerprint", async () => {
    const snapshot = makeSnapshot();
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <PairingQrDialog open={true} onOpenChange={() => {}} />, engine);
    await settle();

    // A viewBox-only SVG collapsed to 0×0 inside the WebKit dialog flex. The
    // explicit dimensions are what makes the QR scannable there.
    const svg = document.querySelector(".qr-paper svg");
    expect(svg).not.toBeNull();
    expect(svg).toHaveAttribute("width", "320");
    expect(svg).toHaveAttribute("height", "320");
    expect(screen.getByText(snapshot.status.identity_fingerprint)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "复制证书指纹" })).toBeInTheDocument();
  });

  it("shows the unavailable state without an address", async () => {
    const snapshot = makeSnapshot({
      network: { ...makeSnapshot().network, local_address: "" },
    });
    const engine = createMockEngine({ snapshot: () => snapshot });

    renderWithEngine(() => <PairingQrDialog open={true} onOpenChange={() => {}} />, engine);
    await settle();

    expect(screen.getByText("暂时拿不到本机地址，稍后再试。")).toBeInTheDocument();
    expect(document.querySelector(".qr-paper svg")).toBeNull();
  });
});
