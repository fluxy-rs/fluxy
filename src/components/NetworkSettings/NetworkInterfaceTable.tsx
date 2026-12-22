import { For, Show } from "solid-js";

import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import type { InterfaceOptionView } from "../../bindings";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** Every interface, with the current, recommended and down ones marked. */
export function NetworkInterfaceTable(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();
  const options = () => props.state.network().interface_options;

  const badge = (label: string, tone: "plain" | "warn") => (
    <span
      class={
        tone === "warn"
          ? "rounded-full bg-warning/10 px-2 py-0.5 text-label text-warning"
          : "rounded-full border border-border px-2 py-0.5 text-label text-muted-foreground"
      }
    >
      {label}
    </span>
  );

  return (
    <div class="flex flex-col gap-2 px-4 py-3">
      <span class="text-sm font-medium">{t("network.interfaceList")}</span>
      <ul class="flex flex-col gap-2 px-4 py-3">
        <For each={options()}>
          {(option: InterfaceOptionView) => (
            <li>
              <button
                type="button"
                class={[
                  "flex flex-col gap-1 rounded-lg border border-border p-3 text-left transition-colors hover:bg-muted aria-pressed:border-primary aria-pressed:bg-accent",
                  {
                    "is-selected": props.state.isSelected(option),
                    "is-current": props.state.isCurrent(option),
                  },
                ]}
                aria-pressed={ariaBoolean(props.state.isSelected(option))}
                disabled={props.state.mode() !== "manual" || !option.up}
                title={t("network.interfaceSelect", { label: option.label })}
                onClick={() => props.state.chooseInterface(option)}
              >
                <span class="flex items-center gap-2">
                  <strong>{option.label}</strong>
                  <span class="rounded-full bg-muted px-2 py-0.5 text-label text-muted-foreground">
                    {t(props.state.kindKey(option.kind))}
                  </span>
                  <Show when={props.state.isCurrent(option)}>
                    {badge(t("network.interfaceCurrent"), "plain")}
                  </Show>
                  <Show when={option.recommended}>
                    {badge(t("network.interfaceRecommended"), "plain")}
                  </Show>
                  <Show when={option.default_route}>
                    {badge(t("network.interfaceDefaultRoute"), "plain")}
                  </Show>
                  <Show when={option.virtual_adapter}>
                    {badge(t("network.interfaceVirtual"), "warn")}
                  </Show>
                  <Show when={!option.up}>{badge(t("network.interfaceDown"), "warn")}</Show>
                  <span class="ml-auto font-mono text-label text-muted-foreground">
                    {t("network.interfaceIndex", { index: option.index })}
                  </span>
                </span>
                <span class="flex flex-col gap-0.5 font-mono text-xs text-muted-foreground">
                  <For
                    each={option.addresses}
                    fallback={
                      <span class="text-xs text-muted-foreground">{t("network.none")}</span>
                    }
                  >
                    {(value) => (
                      <span class="font-mono text-xs">
                        {value}
                        <Show when={value.includes("%")}> {t("network.addressLinkLocal")}</Show>
                      </span>
                    )}
                  </For>
                </span>
              </button>
            </li>
          )}
        </For>
      </ul>
      <p class="text-xs text-muted-foreground">{t("network.interfaceListHint")}</p>
    </div>
  );
}
