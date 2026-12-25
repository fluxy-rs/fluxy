import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import type { NetworkStatusView } from "../../bindings";
import { showVirtualAdapters } from "../../state/network-filter";
import { makeNetwork, makeSnapshot } from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine } from "../../test/render";
import { ConnectionSettings } from "./ConnectionSettings";

function renderSettings(overrides: Partial<NetworkStatusView> = {}) {
  const engine = createMockEngine({
    snapshot: () => makeSnapshot({ network: makeNetwork(overrides) }),
  });
  renderWithEngine(() => <ConnectionSettings />, engine);
  return engine;
}

describe("ConnectionSettings", () => {
  it("hides virtual/VPN adapters behind a switch that is off by default", () => {
    renderSettings();
    const show = screen.getByRole("switch", { name: "显示虚拟与 VPN 网卡" });
    expect(show).not.toBeChecked();
    expect(showVirtualAdapters()).toBe(false);

    fireEvent.click(show);

    expect(showVirtualAdapters()).toBe(true);
    expect(localStorage.getItem("fluxy.network.showVirtual")).toBe("1");
  });

  it("carries the listener facts and the copyable interface report", async () => {
    const writeText = vi.fn(async (_text: string) => {});
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    renderSettings();

    expect(screen.getByText(/手动选择只在本次运行中有效/)).toBeInTheDocument();
    expect(screen.getByText(/当前使用 Ethernet · 192\.168\.1\.20/)).toBeInTheDocument();
    expect(screen.getByText(/已把套接字绑定到该网卡/)).toBeInTheDocument();
    expect(screen.getByText(/尚未自动重绑/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "复制接口与地址" }));

    await waitFor(() => expect(writeText).toHaveBeenCalled());
    const text = String(writeText.mock.calls[0][0]);
    expect(text).toContain("mode=auto");
    expect(text).toContain("pinned=true");
    expect(text).toContain("Wi-Fi");
    expect(text).toContain("192.168.1.20");
  });

  it("offers IPv4-first by default and switches automatic selection to IPv6-first", async () => {
    const [snapshot, setSnapshot] = createSignal(makeSnapshot());
    const engine = createMockEngine({
      snapshot,
      setIpPreference: vi.fn(async (preference: "ipv4" | "ipv6") => {
        const view = makeNetwork({ ip_preference: preference });
        setSnapshot({ ...snapshot(), network: view });
        return view;
      }),
    });
    renderWithEngine(() => <ConnectionSettings />, engine);

    const group = screen.getByRole("group", { name: "自动选择地址族" });
    const ipv4 = within(group).getByRole("button", { name: "IPv4 优先" });
    const ipv6 = within(group).getByRole("button", { name: "IPv6 优先" });
    expect(ipv4).toHaveAttribute("aria-pressed", "true");
    expect(ipv6).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText(/链路本地地址不参与自动选择/)).toBeInTheDocument();

    fireEvent.click(ipv6);

    await waitFor(() => expect(engine.setIpPreference).toHaveBeenCalledWith("ipv6"));
    await waitFor(() => expect(ipv6).toHaveAttribute("aria-pressed", "true"));
    expect(ipv4).toHaveAttribute("aria-pressed", "false");
  });

  it("shows the unpinned note when the platform cannot pin the socket", () => {
    renderSettings({ interface_pinned: false });

    expect(screen.getByText(/当前平台未固定套接字到网卡/)).toBeInTheDocument();
  });
});
