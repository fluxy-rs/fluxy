import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { ShieldAlert } from "../../lib/icons";
import type { NetworkSwitchState } from "./useNetworkSwitch";

/** Why the listener is not ready. One message, the error if any, and the raw detail. */
export function NetworkSwitchGuidance(props: { state: NetworkSwitchState }) {
  const { t } = useI18n();
  const network = () => props.state.network();

  return (
    <Show when={props.state.isDown() || props.state.failure()}>
      <div class="flex gap-2 rounded-lg bg-warning/10 px-3 py-2 text-xs text-warning" role="alert">
        <ShieldAlert size={16} class="shrink-0" aria-hidden="true" />
        <div class="flex min-w-0 flex-col gap-0.5">
          <p class="text-body-sm">
            {network().address_lost && network().selection_mode === "manual"
              ? t("network.guidanceManualLost")
              : t("network.guidanceUnavailable")}
          </p>
          <Show when={props.state.failure()}>
            {(message) => (
              <p class="text-body-sm text-destructive">
                {t("network.guidanceError", { message: message() })}
              </p>
            )}
          </Show>
          <Show when={network().detail}>
            {(detail) => (
              <p class="truncate text-xs text-muted-foreground" title={detail()}>
                {detail()}
              </p>
            )}
          </Show>
        </div>
      </div>
    </Show>
  );
}
