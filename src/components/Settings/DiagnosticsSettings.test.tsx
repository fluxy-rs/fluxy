import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { DiagnosticsSettings } from "./DiagnosticsSettings";

describe("DiagnosticsSettings", () => {
  it("opens the log directory on desktop instead of reading the log", async () => {
    const engine = createMockEngine({ snapshot: () => makeSnapshot() });
    renderWithEngine(() => <DiagnosticsSettings />, engine);

    expect(screen.getByRole("button", { name: "打开日志目录" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "读取日志" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "打开日志目录" }));

    await waitFor(() => expect(engine.openLogDir).toHaveBeenCalledTimes(1));
    expect(engine.appLogTail).not.toHaveBeenCalled();
  });

  it("keeps the log reader as a mobile component", async () => {
    const engine = createMockEngine({
      mobile: () => true,
      snapshot: () => makeSnapshot(),
      appLogTail: vi.fn(async () => ["line one"]),
    });
    renderWithEngine(() => <DiagnosticsSettings />, engine);

    expect(screen.queryByRole("button", { name: "打开日志目录" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "读取日志" }));

    await waitFor(() => expect(engine.appLogTail).toHaveBeenCalledWith(400));
    expect(await screen.findByText("line one")).toBeInTheDocument();
    expect(engine.openLogDir).not.toHaveBeenCalled();
  });
});
