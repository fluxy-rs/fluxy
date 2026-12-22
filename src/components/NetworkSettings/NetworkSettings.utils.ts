import type { NetworkStatusView } from "../../bindings";
import { formatTime } from "../../lib/format";
import type { useI18n } from "../../i18n";

type Translator = ReturnType<typeof useI18n>["t"];
type Locale = ReturnType<typeof useI18n>["locale"] extends () => infer L ? L : never;

/**
 * The support report for the interface list: one line per adapter, then the
 * binding the runtime actually chose. Pure text, so it lives outside the
 * component and can be eyeballed in a test without rendering anything.
 */
export function interfaceReport(view: NetworkStatusView): string {
  const lines = view.interface_options.map((option) => {
    const marks = [
      option.up ? "up" : "down",
      option.kind,
      `index=${String(option.index)}`,
      option.virtual_adapter ? "virtual" : "physical",
      option.default_route ? "default-route" : "no-default-route",
      option.recommended ? "recommended" : "",
      option.index === view.interface_index ? "active" : "",
    ].filter(Boolean);
    return (
      option.label +
      " (" +
      option.name +
      ") [" +
      marks.join(", ") +
      "] addresses=" +
      (option.addresses.join(", ") || "none")
    );
  });
  return [
    `mode=${view.selection_mode}`,
    `source=${view.selection_source}`,
    `interface=${view.interface ?? "-"}`,
    `address=${view.local_address ?? "-"}`,
    `listen=${view.listen_addr ?? "-"}`,
    `pinned=${String(view.interface_pinned)}`,
    `rebinds=${String(view.rebind_count)}`,
    "",
    ...lines,
  ].join("\n");
}

/** How often, and how recently, the runtime had to rebind the socket. */
export function rebindReport(view: NetworkStatusView, t: Translator, locale: Locale): string {
  if (view.rebind_count === 0) return t("network.rebindNever");
  const base = t("network.rebindCount", { count: view.rebind_count });
  const last = view.last_rebind_ms;
  if (last === null) return base;
  return `${base} · ${t("network.rebindLast", { time: formatTime(last, locale) })}`;
}
