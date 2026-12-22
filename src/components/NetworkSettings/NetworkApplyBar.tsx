import { Show, createSignal } from "solid-js";

import { Check, LoaderCircle, RotateCcw } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { Button, Dialog } from "../../ui";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** The apply bar and the confirmation that warns a switch drops sessions. */
export function NetworkApplyBar(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();
  const [confirmOpen, setConfirmOpen] = createSignal(false);
  const [applying, setApplying] = createSignal(false);
  let applyTrigger: HTMLButtonElement | undefined;

  async function confirm() {
    setApplying(true);
    try {
      await props.state.apply();
    } finally {
      setApplying(false);
      setConfirmOpen(false);
    }
  }

  return (
    <>
      <div class="flex items-center gap-2 px-4 py-3">
        <Show when={props.state.dirty()}>
          <span class="rounded-full bg-warning/10 px-2 py-0.5 text-label text-warning">
            {t("network.pendingChange")}
          </span>
        </Show>
        <Button
          variant="outline"
          onClick={() => {
            props.state.seed();
            props.state.clearFailure();
          }}
          disabled={!props.state.dirty()}
          icon={<RotateCcw size={14} />}
        >
          {t("network.revert")}
        </Button>
        <Button
          ref={(element) => {
            applyTrigger = element;
          }}
          disabled={!props.state.dirty() || applying()}
          onClick={() => setConfirmOpen(true)}
          icon={applying() ? <LoaderCircle size={14} class="animate-spin" /> : <Check size={14} />}
        >
          {t("network.apply")}
        </Button>
      </div>

      <Dialog
        open={confirmOpen()}
        onOpenChange={setConfirmOpen}
        title={t("network.confirmTitle")}
        description={t("network.confirmBody")}
        width="sm"
        returnFocus={applyTrigger}
        footer={
          <>
            <Button variant="outline" onClick={() => setConfirmOpen(false)} disabled={applying()}>
              {t("common.cancel")}
            </Button>
            <Button
              onClick={() => void confirm()}
              disabled={applying()}
              icon={
                applying() ? <LoaderCircle size={14} class="animate-spin" /> : <Check size={14} />
              }
            >
              {t("network.confirmAction")}
            </Button>
          </>
        }
      >
        <p class="text-xs text-destructive">{t("network.confirmWarning")}</p>
      </Dialog>
    </>
  );
}
