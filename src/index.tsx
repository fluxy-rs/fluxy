/* @refresh reload */
import { Show } from "solid-js";
import { render } from "@solidjs/web";
import { createRouter, defineRoutes, hashHistory, useNavigate } from "@solidjs/router";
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
 *
 * Router 2 removed `<Navigate>`; its 1.x body was a synchronous
 * `navigate(href, { replace: true })` in setup, so that is what this is.
 */
function HomeRedirect() {
  const navigate = useNavigate();
  navigate("/devices", { replace: true });
  return null;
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

// Router 2 defines the tree as data, not as <Route> children. Keep this list in
// step with src/nav.ts: the rail marks a destination active by its href.
const routes = defineRoutes([
  { path: "/", component: HomeRedirect },
  { path: "/devices", component: RootPage },
  { path: "/devices/:deviceId", component: DeviceDetail },
  { path: "/send", component: MobilePage },
  { path: "/chat", component: ChatPage },
  { path: "/chat/:deviceId", component: ChatPage },
  { path: "/clipboard", component: ClipboardPage },
  { path: "/settings", component: SettingsPage },
  { path: "/settings/advanced", component: AdvancedSettingsPage },
  { path: "/help", component: HelpPage },
]);

// One router per app, created once. Hash history on purpose: the desktop shell
// serves the bundle from tauri.localhost and the phone from inside the APK.
const Router = createRouter({ routes, history: hashHistory() });

render(
  () => (
    <ThemeProvider>
      <I18nProvider>
        <EngineProvider>
          <UpdateProvider>
            <Router>{(props) => <AppShell>{props.children}</AppShell>}</Router>
          </UpdateProvider>
        </EngineProvider>
      </I18nProvider>
    </ThemeProvider>
  ),
  document.getElementById("root") as HTMLElement,
);
