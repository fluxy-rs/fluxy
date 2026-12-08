import { render, screen, waitFor } from "@solidjs/testing-library";
import { createRouter, memoryHistory } from "@solidjs/router";
import { createSignal } from "solid-js";
import { describe, expect, it, vi } from "vitest";
import { AppShell } from "./AppShell";
import { HomePage } from "../pages/HomePage";
import { I18nProvider } from "../i18n";
import { ThemeProvider } from "../theme";
import type { ShellRequest } from "../state/engine";
import { createMockEngine, MockEngineProvider } from "../test/mock-engine";
import { makeSnapshot } from "../test/fixtures";

function renderShell(shellRequest: () => ShellRequest | null, clear: () => void) {
  const engine = createMockEngine({
    snapshot: () => makeSnapshot(),
    shellRequest,
    clearShellRequest: clear,
  });
  // Router 2: the tree is data and the instance is the provider component.
  // memory history keeps each test independent of jsdom's location.
  const Router = createRouter({
    routes: [
      { path: "/", component: HomePage },
      { path: "/help", component: () => <div>HELP ROUTE</div> },
    ],
    history: memoryHistory("/"),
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

describe("AppShell", () => {
  it("navigates to the help page when the tray asks for it", async () => {
    const [request, setRequest] = createSignal<ShellRequest | null>(null);
    const clearShellRequest = vi.fn(() => setRequest(null));
    renderShell(request, clearShellRequest);

    expect(screen.queryByText("HELP ROUTE")).not.toBeInTheDocument();

    setRequest({ type: "help_requested" });

    await waitFor(() => expect(screen.getByText("HELP ROUTE")).toBeInTheDocument());
    // The request is consumed so a later re-render does not navigate again.
    await waitFor(() => expect(clearShellRequest).toHaveBeenCalled());
  });
});
