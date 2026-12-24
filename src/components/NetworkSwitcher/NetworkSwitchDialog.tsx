import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { Check, LoaderCircle, RotateCcw } from "../../lib/icons";
import { Button, Dialog } from "../../ui";
import { NetworkChoiceList } from "./NetworkChoiceList";
import { NetworkSwitchGuidance } from "./NetworkSwitchGuidance";
import { useNetworkSwitch } from "./useNetworkSwitch";

/** The chooser the list-footer trigger opens. */
export function NetworkSwitchDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useI18n();
  const state = useNetworkSwitch(() => props.open);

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
      contentClass="fx-network-dialog"
      bodyClass="min-h-0 flex-1 overflow-hidden"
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
    </Dialog>
  );
}
