import { For, Show } from "solid-js";

import { Check } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** The address to bind when the chosen interface has more than one. */
export function NetworkAddressPicker(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();

  return (
    <Show when={props.state.mode() === "manual" && props.state.selectedOption()}>
      {(option) => (
        <div class="flex flex-col gap-2 px-4 py-3">
          <span class="text-sm font-medium">{t("network.addressLabel")}</span>
          <Show
            when={option().addresses.length > 1}
            fallback={<p class="font-mono text-xs">{props.state.address() ?? t("network.none")}</p>}
          >
            <div class="flex gap-1" role="group" aria-label={t("network.addressLabel")}>
              <For each={option().addresses}>
                {(value, index) => (
                  <button
                    class={[
                      "rounded-lg border border-border px-3 py-1.5 text-xs text-muted-foreground transition-colors hover:bg-muted aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground",
                      { "is-selected": props.state.address() === value },
                    ]}
                    type="button"
                    aria-pressed={ariaBoolean(props.state.address() === value)}
                    onClick={() => props.state.chooseAddress(value)}
                  >
                    <span class="font-mono text-xs">{value}</span>
                    <Show when={index() === 0}>
                      <span class="rounded-full border border-border px-2 py-0.5 text-label text-muted-foreground">
                        {t("network.addressPreferred")}
                      </span>
                    </Show>
                    <Show when={props.state.address() === value}>
                      <Check size={14} aria-hidden="true" />
                    </Show>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </div>
      )}
    </Show>
  );
}
