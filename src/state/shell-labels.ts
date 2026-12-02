import type { useI18n } from "../i18n";

type Translator = ReturnType<typeof useI18n>["t"];

/**
 * The native menu and notification strings.
 *
 * The table lives here rather than in EngineProvider so the provider keeps only
 * the decision of when to push it to the desktop shell.
 */
export function shellLabels(t: Translator) {
  return {
    open: t("tray.open"),
    quit: t("tray.quit"),
    autoClipboard: t("tray.autoClipboard"),
    autostart: t("tray.autostart"),
    help: t("tray.help"),
    chatTitle: t("notification.chatTitle"),
    chatBody: t("notification.chatBody"),
    clipboardTitle: t("notification.clipboardTitle"),
    clipboardBody: t("notification.clipboardBody"),
    clipboardAppliedTitle: t("notification.clipboardAppliedTitle"),
    clipboardAppliedBody: t("notification.clipboardAppliedBody"),
    transferTitle: t("notification.transferTitle"),
    transferBody: t("notification.transferBody"),
    transferFailedTitle: t("notification.transferFailedTitle"),
    transferFailedBody: t("notification.transferFailedBody"),
  };
}
