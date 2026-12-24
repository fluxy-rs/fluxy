import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { ShieldAlert } from "../../lib/icons";
import type { NetworkSwitchState } from "./useNetworkSwitch";

/** Why the listener is not ready, and what to do next. */
export function NetworkSwitchGuidance(props: { state: NetworkSwitchState }) {
  const { t } = useI18n();
  const network = () => props.state.network();

  return (
    <Show when={props.state.isDown() || props.state.failure()}>
      <div class="flex gap-2 rounded-lg bg-warning/10 px-3 py-2 text-xs text-warning" role="alert">
        <ShieldAlert size={16} class="shrink-0" aria-hidden="true" />
        <div class="flex flex-col gap-1">
          <strong>{t("network.guidanceTitle")}</strong>
          <p class="text-body-sm">
            {network().selection_mode === "manual"
              ? t("network.guidanceManualLost")
              : t("network.guidanceUnavailable")}
          </p>
          <p class="text-body-sm text-muted-foreground">{t("network.guidancePick")}</p>
          <Show when={props.state.failure()}>
            {(message) => (
              <p class="text-body-sm text-destructive">
                {t("network.guidanceError", { message: message() })}
              </p>
            )}
          </Show>
          <Show when={network().detail}>
            {(detail) => <p class="text-xs text-muted-foreground">{detail()}</p>}
          </Show>
        </div>
      </div>
    </Show>
  );
}
