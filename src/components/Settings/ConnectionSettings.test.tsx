import { screen } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { ConnectionSettings } from "./ConnectionSettings";

describe("ConnectionSettings", () => {
  it("keeps the connection page to diagnostics and points at the device page chooser", () => {
    renderWithEngine(
      () => <ConnectionSettings />,
      createMockEngine({ snapshot: () => makeSnapshot() }),
    );

    expect(screen.getByText(/设备页顶部的“本机网络”/)).toBeInTheDocument();
    expect(screen.queryByText("本机网卡")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Wi-Fi/ })).not.toBeInTheDocument();
  });
});
