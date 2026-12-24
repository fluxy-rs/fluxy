import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { Check, LoaderCircle, RotateCcw } from "../../lib/icons";
import { Button, Dialog } from "../../ui";
import { NetworkChoiceList } from "./NetworkChoiceList";
import { NetworkSwitchDetails } from "./NetworkSwitchDetails";
import { NetworkSwitchGuidance } from "./NetworkSwitchGuidance";
import { sourceKey } from "./NetworkSwitcher.utils";
import { useNetworkSwitch } from "./useNetworkSwitch";

/** The chooser the device-page summary opens. */
export function NetworkSwitchDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useI18n();
  const state = useNetworkSwitch(() => props.open);
  const network = () => state.network();

  async function confirm() {
    if (await state.apply()) props.onOpenChange(false);
  }

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={t("network.selectionTitle")}
      description={t("network.selectionBody")}
      width="md"
      dismissible={!state.applying()}
      footer={
        <>
          <Button
            variant="outline"
            disabled={state.applying()}
            onClick={() => props.onOpenChange(false)}
          >
            {t("common.cancel")}
          </Button>
          <Button
            disabled={!state.dirty() || state.applying()}
            onClick={() => void confirm()}
            icon={
              state.applying() ? (
                <LoaderCircle size={14} class="animate-spin" />
              ) : (
                <Check size={14} />
              )
            }
          >
            {t("network.confirmAction")}
          </Button>
        </>
      }
    >
      <NetworkSwitchGuidance state={state} />
      <p class="flex flex-wrap items-center gap-x-2 text-body-sm">
        <span>
          {t("network.currentUsage", {
            interface: network().interface ?? t("network.none"),
            address: network().local_address ?? t("network.none"),
          })}
        </span>
        <span class="text-label text-muted-foreground">
          · {t(sourceKey(network().selection_source))}
        </span>
      </p>
      <NetworkChoiceList state={state} />
      <Show when={state.dirty()}>
        <div class="flex flex-col gap-1.5 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2">
          <div class="flex flex-wrap items-center gap-2">
            <span class="rounded-full bg-warning/15 px-2 py-0.5 text-label text-warning">
              {t("network.pendingChange")}
            </span>
            <strong class="text-xs text-warning">{t("network.confirmTitle")}</strong>
            <Button
              class="ml-auto"
              variant="ghost"
              size="xs"
              icon={<RotateCcw size={12} />}
              disabled={state.applying()}
              onClick={() => state.reset()}
            >
              {t("network.revert")}
            </Button>
          </div>
          <p class="text-body-sm">{t("network.confirmBody")}</p>
          <p class="text-body-sm text-destructive">{t("network.confirmWarning")}</p>
        </div>
      </Show>
      <NetworkSwitchDetails state={state} />
    </Dialog>
  );
}
