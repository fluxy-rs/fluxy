import { Show, createSignal } from "solid-js";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { ChevronDown, Network, ShieldAlert } from "../../lib/icons";
import { useEngine } from "../../state/engine";
import { NetworkSwitchDialog } from "./NetworkSwitchDialog";
import { isNetworkDown } from "./NetworkSwitcher.utils";

/**
 * The local network, at the bottom of the device list rather than across the page.
 *
 * The interface selection used to sit in Settings -> Connection. On a LAN the
 * address walks with the network, so choosing it belongs to the moment of
 * sending a message; a full-width strip above the device page still took too
 * much room, so this is a small footer showing the adapter and address the
 * listener is on. Clicking it opens the chooser.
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
    <section class="shrink-0 border-t border-border" aria-label={t("network.localNetwork")}>
      <button
        type="button"
        class="flex w-full items-center gap-2 px-3 py-2 text-left transition-colors hover:bg-muted/60"
        aria-haspopup="dialog"
        aria-expanded={ariaBoolean(open())}
        aria-label={t("network.switchAria", {
          interface: interfaceLabel(),
          address: addressLabel(),
        })}
        title={t("network.switchAction")}
        onClick={() => setOpen(true)}
      >
        <span
          class={[
            "grid size-6 shrink-0 place-items-center rounded-md",
            down() ? "bg-warning/15 text-warning" : "bg-muted text-muted-foreground",
          ]}
        >
          <Show when={down()} fallback={<Network size={14} aria-hidden="true" />}>
            <ShieldAlert size={14} aria-hidden="true" />
          </Show>
        </span>
        <span class="flex min-w-0 flex-1 flex-col leading-tight">
          <span class="flex items-center gap-1.5 text-label text-muted-foreground">
            {t("network.localNetwork")}
            <span class="rounded-full border border-border px-1.5 text-micro">{modeLabel()}</span>
            <Show when={down()}>
              <span class="text-warning">{t("network.stateUnavailable")}</span>
            </Show>
          </span>
          <span class="flex min-w-0 items-baseline gap-1.5">
            <strong class="truncate text-body-sm font-medium">{interfaceLabel()}</strong>
            <span class="truncate font-mono text-label text-muted-foreground">
              {addressLabel()}
            </span>
          </span>
        </span>
        <ChevronDown size={14} class="shrink-0 text-muted-foreground" aria-hidden="true" />
      </button>

      <Show when={down()}>
        <p class="flex items-start gap-1.5 px-3 pb-2 text-label text-warning" role="alert">
          <ShieldAlert size={14} class="mt-0.5 shrink-0" aria-hidden="true" />
          <span>
            {network().address_lost && network().selection_mode === "manual"
              ? t("network.guidanceManualLost")
              : t("network.guidanceUnavailable")}
          </span>
        </p>
      </Show>

      <NetworkSwitchDialog open={open()} onOpenChange={setOpen} />
    </section>
  );
}
