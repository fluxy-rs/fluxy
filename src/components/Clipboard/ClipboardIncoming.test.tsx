import { fireEvent, screen } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { makeShare, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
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
});
