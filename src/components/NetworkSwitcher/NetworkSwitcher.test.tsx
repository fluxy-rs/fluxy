import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import type { NetworkStatusView } from "../../bindings";
import { makeNetwork, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { NetworkSwitcher } from "./NetworkSwitcher";

function renderSwitcher(
  networkOverrides: Partial<NetworkStatusView> = {},
  engineOverrides: Parameters<typeof createMockEngine>[0] = {},
) {
  const engine = createMockEngine({
    snapshot: () => makeSnapshot({ network: makeNetwork(networkOverrides) }),
    ...engineOverrides,
  });
  renderWithEngine(() => <NetworkSwitcher />, engine);
  return engine;
}

function openChooser() {
  fireEvent.click(screen.getByRole("button", { name: "切换网络接口：Ethernet · 192.168.1.20" }));
  return screen.getByRole("dialog");
}

describe("NetworkSwitcher", () => {
  it("shows the adapter and address the listener is on, next to the devices", () => {
    renderSwitcher();

    expect(screen.getByText("本机网络")).toBeInTheDocument();
    expect(screen.getByText("Ethernet")).toBeInTheDocument();
    expect(screen.getByText("192.168.1.20")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "切换网络接口：Ethernet · 192.168.1.20" }),
    ).toBeInTheDocument();
  });

  it("switches to another adapter address after choosing it", async () => {
    const engine = renderSwitcher();
    const dialog = openChooser();

    fireEvent.click(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "切换并重绑" }));

    await waitFor(() =>
      expect(engine.setNetworkSelection).toHaveBeenCalledWith("manual", "Wi-Fi", "10.0.0.5"),
    );
  });

  it("offers automatic selection as one click back to the default route", async () => {
    const engine = renderSwitcher({
      selection_mode: "manual",
      selection_source: "manual",
      interface: "Ethernet",
      local_address: "192.168.1.20",
      interface_index: 7,
    });
    const dialog = openChooser();

    fireEvent.click(within(dialog).getByRole("button", { name: /^自动/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "切换并重绑" }));

    await waitFor(() =>
      expect(engine.setNetworkSelection).toHaveBeenCalledWith("auto", null, null),
    );
  });

  it("marks the current choice and cannot apply it again", () => {
    renderSwitcher({
      selection_mode: "manual",
      selection_source: "manual",
      interface: "Ethernet",
      local_address: "192.168.1.20",
      interface_index: 7,
    });
    const dialog = openChooser();
    const current = within(dialog).getByRole("button", { name: /Ethernet.*192\.168\.1\.20/ });

    expect(current).toHaveAttribute("aria-pressed", "true");
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeDisabled();

    fireEvent.click(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ }));
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeEnabled();

    fireEvent.click(within(dialog).getByRole("button", { name: "还原" }));
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeDisabled();
  });

  it("marks automatic as the current choice while the runtime is on automatic", () => {
    renderSwitcher();
    const dialog = openChooser();

    expect(within(dialog).getByRole("button", { name: /^自动/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(dialog).getByRole("button", { name: /^自动/ })).toHaveTextContent("使用中");
  });

  it("marks virtual and disconnected adapters and will not pick a down one", () => {
    renderSwitcher({
      interface_options: [
        {
          name: "vEthernet (Default Switch)",
          label: "vEthernet (Default Switch)",
          kind: "ethernet",
          index: 22,
          up: true,
          virtual_adapter: true,
          default_route: true,
          addresses: ["172.20.16.1"],
          recommended: false,
        },
        {
          name: "Ethernet",
          label: "Ethernet",
          kind: "ethernet",
          index: 7,
          up: false,
          virtual_adapter: false,
          default_route: false,
          addresses: ["169.254.210.249"],
          recommended: false,
        },
      ],
    });
    const dialog = openChooser();

    expect(within(dialog).getByText("虚拟/VPN")).toBeInTheDocument();
    expect(within(dialog).getByText("未连接")).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: /Ethernet.*169\.254\.210\.249/ }),
    ).toBeDisabled();
  });

  it("keeps the failed proposal and says how to recover", async () => {
    renderSwitcher(
      {},
      {
        setNetworkSelection: vi.fn(async (): Promise<NetworkStatusView> => {
          throw new Error("network_unavailable: the chosen address 10.0.0.5 on Wi-Fi is gone");
        }),
      },
    );
    const dialog = openChooser();

    fireEvent.click(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "切换并重绑" }));

    await waitFor(() => expect(within(dialog).getByText(/如何恢复/)).toBeInTheDocument());
    expect(within(dialog).getByText(/最近一次错误：network_unavailable/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeEnabled();
  });

  it("points a lost manual address at the chooser instead of leaving it stuck", async () => {
    renderSwitcher({
      state: "unavailable",
      selection_mode: "manual",
      selection_source: "manual",
      interface_index: null,
      local_address: "10.0.0.99",
      detail: "the chosen address 10.0.0.99 on Wi-Fi is gone",
    });

    expect(screen.getByRole("alert")).toHaveTextContent(/所选地址已不存在/);
    fireEvent.click(screen.getByRole("button", { name: /切换网络接口/ }));
    const dialog = screen.getByRole("dialog");

    expect(
      within(dialog).getByText(/the chosen address 10.0.0.99 on Wi-Fi is gone/),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ }));
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeEnabled();
  });

  it("copies the interface list and addresses for support", async () => {
    const writeText = vi.fn(async (_text: string) => {});
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    renderSwitcher();
    const dialog = openChooser();

    fireEvent.click(within(dialog).getByRole("button", { name: "复制接口与地址" }));

    await waitFor(() => expect(writeText).toHaveBeenCalled());
    const text = String(writeText.mock.calls[0][0]);
    expect(text).toContain("mode=auto");
    expect(text).toContain("pinned=true");
    expect(text).toContain("Wi-Fi");
    expect(text).toContain("192.168.1.20");
  });
});
