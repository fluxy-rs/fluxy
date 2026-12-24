import { For, Show, type Accessor } from "solid-js";
import type { JSX } from "@solidjs/web";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { Check } from "../../lib/icons";
import type { AddressChoice, NetworkChoice } from "./NetworkSwitcher.utils";
import { choiceForAddress, kindKey } from "./NetworkSwitcher.utils";
import type { NetworkSwitchState } from "./useNetworkSwitch";

function Badge(props: { children: JSX.Element; tone?: "warn" }) {
  return (
    <span
      class={
        props.tone === "warn"
          ? "rounded-full bg-warning/10 px-2 py-0.5 text-label text-warning"
          : "rounded-full border border-border px-2 py-0.5 text-label text-muted-foreground"
      }
    >
      {props.children}
    </span>
  );
}

/** One row of the picker. The whole row is the target, like the adapter table used to be. */
function ChoiceButton(props: {
  pressed: boolean;
  disabled?: boolean;
  onSelect: () => void;
  children: JSX.Element;
}) {
  return (
    <button
      type="button"
      class="flex w-full flex-col gap-1 rounded-lg border border-border p-3 text-left transition-colors hover:bg-muted aria-pressed:border-primary aria-pressed:bg-accent disabled:cursor-not-allowed disabled:opacity-50"
      aria-pressed={ariaBoolean(props.pressed)}
      disabled={props.disabled}
      onClick={() => props.onSelect()}
    >
      {props.children}
    </button>
  );
}

function AddressOption(props: { state: NetworkSwitchState; choice: Accessor<AddressChoice> }) {
  const { t } = useI18n();
  const option = () => props.choice().option;
  const value = () => choiceForAddress(option(), props.choice().address);
  const pressed = () => props.state.isPending(value());

  return (
    <ChoiceButton
      pressed={pressed()}
      disabled={props.state.applying() || !option().up}
      onSelect={() => props.state.chooseAddress(option(), props.choice().address)}
    >
      <span class="flex w-full flex-wrap items-center gap-1.5">
        <strong>{option().label}</strong>
        <Badge>{t(kindKey(option().kind))}</Badge>
        <Show when={props.state.isCurrent(value())}>
          <Badge>{t("network.interfaceCurrent")}</Badge>
        </Show>
        <Show when={option().recommended}>
          <Badge>{t("network.interfaceRecommended")}</Badge>
        </Show>
        <Show when={option().default_route}>
          <Badge>{t("network.interfaceDefaultRoute")}</Badge>
        </Show>
        <Show when={option().virtual_adapter}>
          <Badge tone="warn">{t("network.interfaceVirtual")}</Badge>
        </Show>
        <Show when={!option().up}>
          <Badge tone="warn">{t("network.interfaceDown")}</Badge>
        </Show>
        <Show when={pressed()}>
          <Check size={14} class="ml-auto shrink-0 text-primary" aria-hidden="true" />
        </Show>
      </span>
      <span class="flex flex-wrap items-center gap-2">
        <span class="font-mono text-xs">{props.choice().address}</span>
        <Show when={props.choice().preferred}>
          <Badge>{t("network.addressPreferred")}</Badge>
        </Show>
        <Show when={props.choice().address.includes("%")}>
          <span class="text-label text-muted-foreground">{t("network.addressLinkLocal")}</span>
        </Show>
        <span class="ml-auto font-mono text-label text-muted-foreground">
          {t("network.interfaceIndex", { index: option().index })}
        </span>
      </span>
    </ChoiceButton>
  );
}

export function NetworkChoiceList(props: { state: NetworkSwitchState }) {
  const { t } = useI18n();
  const auto: NetworkChoice = { mode: "auto" };

  return (
    <div
      class="flex min-h-0 flex-1 flex-col gap-2"
      role="group"
      aria-label={t("network.modeLabel")}
    >
      <ChoiceButton
        pressed={props.state.isPending(auto)}
        disabled={props.state.applying()}
        onSelect={() => props.state.chooseAuto()}
      >
        <span class="flex w-full items-center gap-1.5">
          <strong>{t("network.modeAuto")}</strong>
          <Show when={props.state.isCurrent(auto)}>
            <Badge>{t("network.interfaceCurrent")}</Badge>
          </Show>
          <Show when={props.state.isPending(auto)}>
            <Check size={14} class="ml-auto shrink-0 text-primary" aria-hidden="true" />
          </Show>
        </span>
        <span class="text-label text-muted-foreground">{t("network.modeAutoHint")}</span>
      </ChoiceButton>

      <div class="flex flex-col gap-0.5 pt-1">
        <span class="text-sm font-medium">{t("network.interfaceList")}</span>
        <span class="text-label text-muted-foreground">{t("network.modeManualHint")}</span>
      </div>
      <ul class="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto">
        <For each={props.state.choices()} keyed={false}>
          {(choice) => (
            <li>
              <AddressOption state={props.state} choice={choice} />
            </li>
          )}
        </For>
      </ul>
      <p class="text-label text-muted-foreground">{t("network.interfaceListHint")}</p>
    </div>
  );
}
