import { Show, createSignal } from "solid-js";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { ChevronDown, Network, ShieldAlert } from "../../lib/icons";
import { useEngine } from "../../state/engine";
import { NetworkSwitchDialog } from "./NetworkSwitchDialog";
import { isNetworkDown } from "./NetworkSwitcher.utils";

/**
 * The local network, where it is needed: at the top of the device page.
 *
 * The interface selection used to sit in Settings -> Connection. On a LAN the
 * address walks with the network, so choosing it belongs to the moment of
 * sending a message rather than to a one-time preference: this strip always
 * shows the adapter and address the listener is on, and opens the picker that
 * switches them without a trip through Settings.
 */
export function NetworkSwitcher() {
  const engine = useEngine();
  const { t } = useI18n();
  const [open, setOpen] = createSignal(false);
  const network = () => engine.snapshot()!.network;
  const down = () => isNetworkDown(network().state);
  const interfaceLabel = () => network().interface ?? t("network.none");
  const addressLabel = () => network().local_address ?? t("network.none");
  const modeLabel = () =>
    network().selection_mode === "manual" ? t("network.modeManual") : t("network.modeAuto");

  return (
    <section class="shrink-0 px-3 pt-3" aria-label={t("network.localNetwork")}>
      <button
        type="button"
        class={[
          "flex w-full items-center gap-2.5 rounded-xl border bg-card px-3 py-2.5 text-left transition-colors hover:bg-muted",
          down() ? "border-warning/50" : "border-border",
        ]}
        aria-haspopup="dialog"
        aria-expanded={ariaBoolean(open())}
        aria-label={t("network.switchAria", {
          interface: interfaceLabel(),
          address: addressLabel(),
        })}
        onClick={() => setOpen(true)}
      >
        <span
          class={[
            "grid size-8 shrink-0 place-items-center rounded-lg",
            down() ? "bg-warning/15 text-warning" : "bg-muted text-muted-foreground",
          ]}
        >
          <Show when={down()} fallback={<Network size={16} aria-hidden="true" />}>
            <ShieldAlert size={16} aria-hidden="true" />
          </Show>
        </span>
        <span class="flex min-w-0 flex-1 flex-col gap-0.5">
          <span class="flex flex-wrap items-center gap-1.5 text-label text-muted-foreground">
            {t("network.localNetwork")}
            <span class="rounded-full border border-border px-1.5 text-micro">{modeLabel()}</span>
            <Show when={down()}>
              <span class="text-warning">{t("network.stateUnavailable")}</span>
            </Show>
          </span>
          <span class="flex min-w-0 flex-wrap items-baseline gap-x-1.5">
            <strong class="truncate text-body font-medium">{interfaceLabel()}</strong>
            <span class="font-mono text-body-sm text-muted-foreground">{addressLabel()}</span>
          </span>
        </span>
        <span class="flex shrink-0 items-center gap-1 text-label text-muted-foreground">
          {t("network.switchAction")}
          <ChevronDown size={14} aria-hidden="true" />
        </span>
      </button>

      <Show when={down()}>
        <p class="mt-1.5 flex items-start gap-1.5 px-1 text-label text-warning" role="alert">
          <ShieldAlert size={14} class="mt-0.5 shrink-0" aria-hidden="true" />
          <span>
            {network().selection_mode === "manual"
              ? t("network.guidanceManualLost")
              : t("network.guidanceUnavailable")}
          </span>
        </p>
      </Show>

      <NetworkSwitchDialog open={open()} onOpenChange={setOpen} />
    </section>
  );
}
