import { fireEvent, render, screen } from "@solidjs/testing-library";
import { createRouter, memoryHistory } from "@solidjs/router";
import { describe, expect, it } from "vitest";
import { AppShell } from "../components/AppShell";
import { I18nProvider } from "../i18n";
import { ThemeProvider } from "../theme";
import { MockEngineProvider, createMockEngine } from "../test/mock-engine";
import { makeSnapshot } from "../test/fixtures";
import { SettingsPage } from "./SettingsPage";

function renderSettings() {
  const engine = createMockEngine({ snapshot: () => makeSnapshot() });
  const Router = createRouter({
    routes: [
      { path: "/settings", component: SettingsPage },
      { path: "/settings/:section", component: SettingsPage },
    ],
    history: memoryHistory("/settings"),
  });
  return render(() => (
    <ThemeProvider>
      <I18nProvider>
        <MockEngineProvider engine={engine}>
          <Router>{(props) => <AppShell>{props.children}</AppShell>}</Router>
        </MockEngineProvider>
      </I18nProvider>
    </ThemeProvider>
  ));
}

describe("SettingsPage", () => {
  it("carries the local network trigger at the bottom of the settings list", async () => {
    renderSettings();

    expect(
      await screen.findByRole("button", {
        name: "切换网络接口：Ethernet · 192.168.1.20",
      }),
    ).toBeInTheDocument();
  });

  it("returns from a compact detail to the settings list", async () => {
    // jsdom reports every media query as unmatched, so this is the compact
    // window shape. /settings is the list there; a section URL opens its pane.
    renderSettings();

    await screen.findByRole("region", { name: "设置" });
    const listHidden = () =>
      screen.getByRole("region", { name: "设置" }).className.split(/\s+/).includes("hidden");
    expect(listHidden()).toBe(false);
    expect(screen.getByRole("button", { name: /^通用/ })).not.toHaveAttribute("aria-current");

    fireEvent.click(screen.getByRole("button", { name: /^通用/ }));
    await screen.findByRole("button", { name: "返回设置列表" });
    expect(listHidden()).toBe(true);
    expect(screen.getByRole("button", { name: /^通用/ })).toHaveAttribute("aria-current", "page");

    fireEvent.click(screen.getByRole("button", { name: "返回设置列表" }));
    await Promise.resolve();
    expect(listHidden()).toBe(false);
    expect(screen.getByRole("button", { name: /^通用/ })).not.toHaveAttribute("aria-current");
  });
});
