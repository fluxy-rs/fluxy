import { Show } from "solid-js";
import { ShieldAlert } from "../../lib/icons";
import { useI18n } from "../../i18n";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** The actionable block shown when the runtime is down or the last apply failed. */
export function NetworkGuidance(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();
  const network = () => props.state.network();

  return (
    <Show when={props.state.isDown() || props.state.failure()}>
      <div class="rounded-lg bg-warning/10 px-3 py-2 text-xs text-warning" role="alert">
        <ShieldAlert size={16} aria-hidden="true" />
        <div>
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
            {(detail) => <p class="px-4 py-3 text-xs text-muted-foreground">{detail()}</p>}
          </Show>
        </div>
      </div>
    </Show>
  );
}
