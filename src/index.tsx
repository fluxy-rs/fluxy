/* @refresh reload */
import { Show } from "solid-js";
import { render } from "solid-js/web";
import { HashRouter, Navigate, Route } from "@solidjs/router";
import { AppShell } from "./components/AppShell";
import { I18nProvider } from "./i18n";
import { EngineProvider } from "./state/engine";
import { UpdateProvider } from "./state/update";
import { ThemeProvider } from "./theme";
import { ClipboardPage } from "./pages/ClipboardPage";
import { HelpPage } from "./pages/HelpPage";
import { ChatPage } from "./pages/ChatPage";
import { DevicePage } from "./pages/DevicePage";
import { MobilePage } from "./pages/MobilePage";
import { createCompact } from "./lib/viewport";
import { SettingsPage } from "./pages/SettingsPage";
import { AdvancedSettingsPage } from "./pages/AdvancedSettingsPage";
import "./styles.css";

/**
 * The device section: a list on a desktop, the list-or-details page on a phone.
 *
 * Desktop opens here because the one thing a new install has to do is pair. A
 * phone keeps its own device page, because pairing there lives behind the
 * header actions.
 */
function RootPage() {
  const compact = createCompact();
  return (
    <Show when={compact()} fallback={<DevicePage />}>
      <MobilePage />
    </Show>
  );
}

/**
 * The root forwards to the device section.
 *
 * It used to *be* the device list, which left /devices - the address anyone
 * would try first - as a blank page, because only /devices/:id existed. The
 * list lives at /devices now, so a stale bookmark and the brand in the rail
 * both land somewhere sensible.
 */
function HomeRedirect() {
  return <Navigate href="/devices" />;
}

/// One device's details. Desktop shows it beside the list; a phone has no room
/// for that, so it falls back to the list page.
function DeviceDetail() {
  const compact = createCompact();
  return (
    <Show when={compact()} fallback={<DevicePage />}>
      <MobilePage />
    </Show>
  );
}

render(
  () => (
    <ThemeProvider>
      <I18nProvider>
        <EngineProvider>
          <UpdateProvider>
            <HashRouter root={AppShell}>
              <Route path="/" component={HomeRedirect} />
              <Route path="/devices" component={RootPage} />
              <Route path="/devices/:deviceId" component={DeviceDetail} />
              <Route path="/send" component={MobilePage} />
              <Route path="/chat" component={ChatPage} />
              <Route path="/chat/:deviceId" component={ChatPage} />
              <Route path="/clipboard" component={ClipboardPage} />
              <Route path="/settings" component={SettingsPage} />
              <Route path="/settings/advanced" component={AdvancedSettingsPage} />
              <Route path="/help" component={HelpPage} />
            </HashRouter>
          </UpdateProvider>
        </EngineProvider>
      </I18nProvider>
    </ThemeProvider>
  ),
  document.getElementById("root") as HTMLElement,
);
