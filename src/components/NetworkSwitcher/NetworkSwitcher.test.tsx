import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { NetworkStatusView } from "../../bindings";
import { makeNetwork, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { setShowVirtualAdapters } from "../../state/network-filter";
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
  fireEvent.click(screen.getByRole("button", { name: /^切换网络接口：/ }));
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

    expect(within(dialog).getByText("手动仅本次运行有效")).toBeInTheDocument();
    expect(current).toHaveAttribute("aria-pressed", "true");
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeDisabled();

    const wifi = within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ });
    fireEvent.click(wifi);
    expect(wifi).toHaveAttribute("aria-pressed", "true");
    expect(current).toHaveAttribute("aria-pressed", "false");
    expect(current).toHaveTextContent("使用中");
    expect(within(dialog).getByText(/切换会断开当前连接/)).toBeInTheDocument();
    expect(within(dialog).getByText(/对端需要重新发现本机/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeEnabled();

    fireEvent.click(within(dialog).getByRole("button", { name: "还原" }));
    expect(wifi).toHaveAttribute("aria-pressed", "false");
    expect(current).toHaveAttribute("aria-pressed", "true");
    expect(within(dialog).queryByText(/切换会断开当前连接/)).toBeNull();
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
    expect(within(dialog).getByRole("button", { name: /^自动/ })).toHaveTextContent("IPv4 优先");
  });

  it("shows the IPv6-first mode on the automatic choice when that is the preference", () => {
    renderSwitcher({ ip_preference: "ipv6" });
    const dialog = openChooser();

    expect(within(dialog).getByRole("button", { name: /^自动/ })).toHaveTextContent("IPv6 优先");
  });

  it("hides virtual/VPN adapters by default and shows them once enabled", async () => {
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

    expect(within(dialog).queryByText("虚拟/VPN")).toBeNull();
    expect(within(dialog).queryByText("172.20.16.1")).toBeNull();
    expect(within(dialog).getByText("未连接")).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: /Ethernet.*169\.254\.210\.249/ }),
    ).toBeDisabled();

    setShowVirtualAdapters(true);
    await settle();
    expect(within(dialog).getByText("虚拟/VPN")).toBeInTheDocument();
    expect(within(dialog).getByText("172.20.16.1")).toBeInTheDocument();
  });

  it("keeps the virtual adapter in use visible even while the filter is off", () => {
    renderSwitcher({
      interface: "vEthernet (Default Switch)",
      local_address: "172.20.16.1",
      interface_index: 22,
      selection_mode: "manual",
      selection_source: "manual",
      interface_options: [
        {
          name: "vEthernet (Default Switch)",
          label: "vEthernet (Default Switch)",
          kind: "ethernet",
          index: 22,
          up: true,
          virtual_adapter: true,
          default_route: false,
          addresses: ["172.20.16.1"],
          recommended: false,
        },
        {
          name: "Ethernet",
          label: "Ethernet",
          kind: "ethernet",
          index: 7,
          up: true,
          virtual_adapter: false,
          default_route: true,
          addresses: ["192.168.1.20"],
          recommended: true,
        },
      ],
    });
    const dialog = openChooser();
    const current = within(dialog).getByRole("button", {
      name: /vEthernet.*172\.20\.16\.1/,
    });

    expect(current).toHaveAttribute("aria-pressed", "true");
    expect(current).toHaveTextContent("使用中");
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

    await waitFor(() =>
      expect(within(dialog).getByText(/监听未就绪。请选择另一块网卡/)).toBeInTheDocument(),
    );
    expect(within(dialog).getByText(/最近一次错误：network_unavailable/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeEnabled();
  });

  it("points a lost manual address at the chooser instead of leaving it stuck", async () => {
    renderSwitcher({
      state: "unavailable",
      selection_mode: "manual",
      selection_source: "manual",
      address_lost: true,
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

  it("keeps the generic unavailable copy when a manual listener fails to bind", () => {
    renderSwitcher({
      state: "unavailable",
      selection_mode: "manual",
      selection_source: "manual",
      detail: "listener failed: address already in use",
    });

    expect(screen.getByRole("alert")).toHaveTextContent(/监听未就绪/);
    expect(screen.getByRole("alert")).not.toHaveTextContent(/所选地址已不存在/);
  });

  it("keeps a focused option through an unrelated snapshot refresh", async () => {
    const [snapshot, setSnapshot] = createSignal(makeSnapshot({ network: makeNetwork() }));
    const engine = createMockEngine({ snapshot });
    renderWithEngine(() => <NetworkSwitcher />, engine);
    const dialog = openChooser();
    const wifi = within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ });
    wifi.focus();
    expect(document.activeElement).toBe(wifi);

    setSnapshot({ ...snapshot(), transfers: [] });
    await settle();

    expect(wifi.isConnected).toBe(true);
    expect(document.activeElement).toBe(wifi);
    expect(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ })).toBe(wifi);
  });

  it("blocks a second switch and dismissal while the first is in flight", async () => {
    let finish: (view: NetworkStatusView) => void = () => {};
    const inFlight = new Promise<NetworkStatusView>((resolve) => {
      finish = resolve;
    });
    const engine = renderSwitcher({}, { setNetworkSelection: vi.fn(() => inFlight) });
    const dialog = openChooser();

    fireEvent.click(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "切换并重绑" }));
    expect(engine.setNetworkSelection).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "切换并重绑" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: /Wi-Fi.*10\.0\.0\.5/ })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "还原" })).toBeDisabled();

    finish(makeNetwork());
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(engine.setNetworkSelection).toHaveBeenCalledTimes(1);
  });

  it("does not call the transient stopped state a lost address", () => {
    renderSwitcher({
      state: "stopped",
      selection_mode: "manual",
      selection_source: "manual",
    });

    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText(/所选地址已不存在/)).toBeNull();
  });

  it("marks the recommended adapter and the default route", () => {
    renderSwitcher();
    const dialog = openChooser();

    expect(within(dialog).getByText("推荐")).toBeInTheDocument();
    expect(within(dialog).getByText("默认路由")).toBeInTheDocument();
  });
});
