import type { PeerSummary } from "../../bindings";
import type { useI18n } from "../../i18n";

type Translator = ReturnType<typeof useI18n>["t"];
type Locale = ReturnType<typeof useI18n>["locale"] extends () => infer L ? L : never;

/** "Vendor Model · 192.168.1.4", skipping whichever half is unknown. */
export function deviceSubtitle(peer: PeerSummary): string {
  const hardware = [peer.manufacturer, peer.model].filter(Boolean).join(" ");
  const address = peer.addresses[0] ?? "";
  return [hardware, address].filter(Boolean).join(" · ");
}

/** The pairing date, in the reader's locale. */
export function formatPairedAt(t: Translator, locale: Locale, ms: number): string {
  if (!ms) return t("devices.neverPaired");
  return new Date(ms).toLocaleDateString(locale, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}
