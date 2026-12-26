import { createEffect } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { toast } from "../ui";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { useTheme } from "../theme";

/** The document title for a route, as a translation key. */
function titleKey(pathname: string): string {
  if (pathname.startsWith("/clipboard")) return "clipboard.title";
  if (pathname.startsWith("/settings")) return "settings.title";
  if (pathname.startsWith("/devices")) return "nav.devices";
  return "nav.devices";
}

/**
 * The shell's side effects: document title, window chrome colour, and the two
 * queues the native side pushes into the window.
 *
 * Solid 2 splits an effect into a tracking compute and an untracked apply, so
 * each of these reads exactly the value it depends on and performs every write
 * in the second phase - writing a signal from the compute phase is an error.
 */
export function useShellEffects() {
  const engine = useEngine();
  const { t } = useI18n();
  const theme = useTheme();
  const location = useLocation();
  const navigate = useNavigate();

  createEffect(
    () => t(titleKey(location.pathname)),
    (title) => {
      document.title = `${title} · Fluxy`;
    },
  );

  createEffect(
    () => theme.resolved(),
    () => {
      // Keep the window behind the status bar on the page background. The colour
      // comes from the stylesheet so a theme change moves both together; the read
      // is deferred because the stylesheet applies after this effect runs.
      queueMicrotask(() => {
        const value = getComputedStyle(document.documentElement).getPropertyValue("--fx-bg").trim();
        if (value) void engine.setChromeColor(value).catch(() => undefined);
      });
    },
  );

  // The tray cannot drive the router, so it raises a shell request instead.
  createEffect(
    () => engine.shellRequest(),
    (request) => {
      if (!request) return;
      engine.clearShellRequest();
      if (request.type === "help_requested") navigate("/settings/about");
    },
  );

  createEffect(
    () => engine.pairingNotice(),
    (notice) => {
      if (!notice) return;
      if (notice.kind === "succeeded") {
        toast.success(t("pairing.successToast", { name: notice.device_name }));
      } else if (notice.code === "pairing_expired") {
        toast.error(t("pairing.expiredToast"));
      } else if (notice.code === "pairing_rejected" || notice.code === "sas_mismatch") {
        toast.error(t("pairing.rejectedToast"));
      } else {
        const key = `error.code.${notice.code}`;
        const localized = t(key);
        toast.error(
          localized === key ? t("pairing.failedToast", { message: notice.message }) : localized,
        );
      }
      engine.clearPairingNotice();
    },
  );
}
