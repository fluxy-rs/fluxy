import type { InterfaceOptionView, NetworkStatusView } from "../../bindings";
import { formatTime } from "../../lib/format";
import type { useI18n } from "../../i18n";

type Translator = ReturnType<typeof useI18n>["t"];
type Locale = ReturnType<typeof useI18n>["locale"] extends () => infer L ? L : never;

/** Platform interface classes, as the backend names them. */
const KIND_KEYS: Record<string, string> = {
  ethernet: "network.kindEthernet",
  wireless: "network.kindWireless",
  tunnel: "network.kindTunnel",
  loopback: "network.kindLoopback",
  point_to_point: "network.kindPointToPoint",
  other: "network.kindOther",
};

/** Why the picker chose the active address. */
const SOURCE_KEYS: Record<string, string> = {
  default_route: "network.sourceDefaultRoute",
  private_address: "network.sourcePrivateAddress",
  first_available: "network.sourceFirstAvailable",
  loopback: "network.sourceLoopback",
  manual: "network.sourceManual",
};

export function kindKey(kind: string): string {
  return KIND_KEYS[kind] ?? "network.kindOther";
}

export function sourceKey(source: string): string {
  return SOURCE_KEYS[source] ?? "network.sourceFirstAvailable";
}

/**
 * What the switcher is about to apply: either the automatic picker or one
 * adapter address. The interface name is the value the backend takes back; the
 * label is only ever for display.
 */
export type NetworkChoice = { mode: "auto" } | { mode: "manual"; name: string; address: string };

/** One selectable address on one adapter, with everything the row renders. */
export type AddressChoice = {
  option: InterfaceOptionView;
  address: string;
  preferred: boolean;
};

export function addressChoices(network: NetworkStatusView): AddressChoice[] {
  return network.interface_options.flatMap((option) =>
    option.addresses.map((address, index) => ({
      option,
      address,
      preferred: index === 0,
    })),
  );
}

export function choiceForAddress(option: InterfaceOptionView, address: string): NetworkChoice {
  return { mode: "manual", name: option.name, address };
}

/** The selection the runtime is on right now, when the picker can name it. */
export function currentChoice(network: NetworkStatusView): NetworkChoice | null {
  if (network.selection_mode !== "manual") return { mode: "auto" };
  const address = network.local_address;
  if (address === null) return null;
  const option = network.interface_options.find(
    (candidate) => candidate.index === network.interface_index,
  );
  if (!option) return null;
  return { mode: "manual", name: option.name, address };
}

export function isCurrentChoice(network: NetworkStatusView, choice: NetworkChoice): boolean {
  if (choice.mode === "auto") return network.selection_mode === "auto";
  if (network.selection_mode !== "manual") return false;
  if (network.local_address !== choice.address) return false;
  const option = network.interface_options.find((candidate) => candidate.name === choice.name);
  return option?.index === network.interface_index;
}

export function sameChoice(left: NetworkChoice | null, right: NetworkChoice | null): boolean {
  if (!left || !right) return left === right;
  if (left.mode === "auto" || right.mode === "auto") return left.mode === right.mode;
  return left.name === right.name && left.address === right.address;
}

/**
 * Whether the listener could not bind. `stopped` is the transient state a
 * restart passes through after a switch; treating it as lost would flash the
 * "address is gone" warning after every successful change.
 */
export function isNetworkDown(state: string): boolean {
  return state === "unavailable";
}

/**
 * The support report for the interface list: one line per adapter, then the
 * binding the runtime actually chose. Pure text, so it can be eyeballed in a
 * test without rendering anything.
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
