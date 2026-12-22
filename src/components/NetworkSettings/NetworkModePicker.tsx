import { Show } from "solid-js";

import { Check, Network, Wifi } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** Auto or manual, and what the choice means. */
export function NetworkModePicker(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();

  const button = (value: "auto" | "manual", icon: "network" | "wifi") => (
    <button
      class={[
        "rounded-lg border border-border px-3 py-1.5 text-xs text-muted-foreground transition-colors hover:bg-muted aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground",
        { "is-selected": props.state.mode() === value },
      ]}
      type="button"
      aria-pressed={ariaBoolean(props.state.mode() === value)}
      onClick={() => props.state.chooseMode(value)}
    >
      {icon === "network" ? (
        <Network size={15} aria-hidden="true" />
      ) : (
        <Wifi size={15} aria-hidden="true" />
      )}
      <span>{value === "auto" ? t("network.modeAuto") : t("network.modeManual")}</span>
      <Show when={props.state.mode() === value}>
        <Check size={14} aria-hidden="true" />
      </Show>
    </button>
  );

  return (
    <div class="flex flex-col gap-2 px-4 py-3">
      <span class="text-sm font-medium">{t("network.modeLabel")}</span>
      <div class="flex gap-1" role="group" aria-label={t("network.modeLabel")}>
        {button("auto", "network")}
        {button("manual", "wifi")}
      </div>
      <p class="text-xs text-muted-foreground">
        {props.state.mode() === "auto" ? t("network.modeAutoHint") : t("network.modeManualHint")}
      </p>
    </div>
  );
}
