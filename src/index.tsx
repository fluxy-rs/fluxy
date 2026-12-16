/* @refresh reload */
import { render } from "@solidjs/web";
import { createRouter, defineRoutes, hashHistory } from "@solidjs/router";
import { AppShell } from "./components/AppShell";
import { I18nProvider } from "./i18n";
import { EngineProvider } from "./state/engine";
import { UpdateProvider } from "./state/update";
import { ThemeProvider } from "./theme";
import { DevicesPage } from "./pages/DevicesPage";
import { ClipboardPage } from "./pages/ClipboardPage";
import { SettingsPage } from "./pages/SettingsPage";
import "./styles.css";

/**
 * The routes.
 *
 * Three sections, and the only thing that lives in the URL besides the section
 * is which conversation is open: that is the one selection worth surviving a
 * reload and worth giving the phone's back button something to return to.
 * A settings screen is local state inside its section, so a deep link can only
 * land on something that still exists.
 *
 * There is no transfers route. A file is a message: it is started, watched,
 * paused and retried in the conversation it belongs to, with the device it
 * belongs to. A page listing every transfer separates a file from what was said
 * around it, which is the thing this app is not.
 *
 * Hash history on purpose: the desktop shell serves the bundle from
 * tauri.localhost and the phone serves it from inside the APK, and both must
 * resolve the same routes without server-side rewriting.
 */
const routes = defineRoutes([
  { path: "/", component: DevicesPage },
  { path: "/devices", component: DevicesPage },
  { path: "/devices/:deviceId", component: DevicesPage },
  { path: "/clipboard", component: ClipboardPage },
  { path: "/settings", component: SettingsPage },
  { path: "/settings/:section", component: SettingsPage },
  // Older links: these sections were separate routes before the conversation
  // became the whole of a device. A bookmark lands on the section that owns
  // them instead of a blank page.
  { path: "/transfers", component: DevicesPage },
  { path: "/chat", component: DevicesPage },
  { path: "/chat/:deviceId", component: DevicesPage },
  { path: "/help", component: SettingsPage },
  { path: "/settings/advanced", component: SettingsPage },
]);

// One router per app, created once.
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
