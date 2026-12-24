import { createEffect, createMemo, createSignal } from "solid-js";
import type { InterfaceOptionView, NetworkStatusView } from "../../bindings";
import { useI18n } from "../../i18n";
import { copyText } from "../../lib/format";
import { useEngine } from "../../state/engine";
import { showVirtualAdapters } from "../../state/network-filter";
import { toast } from "../../ui";
import {
  addressChoices,
  choiceForAddress,
  currentChoice,
  interfaceReport,
  isCurrentChoice,
  isNetworkDown,
  sameChoice,
  type AddressChoice,
  type NetworkChoice,
} from "./NetworkSwitcher.utils";

export type NetworkSwitchState = {
  network: () => NetworkStatusView;
  choices: () => AddressChoice[];
  pending: () => NetworkChoice | null;
  dirty: () => boolean;
  failure: () => string | null;
  applying: () => boolean;
  isDown: () => boolean;
  isCurrent: (choice: NetworkChoice) => boolean;
  isPending: (choice: NetworkChoice) => boolean;
  chooseAuto: () => void;
  chooseAddress: (option: InterfaceOptionView, address: string) => void;
  reset: () => void;
  apply: () => Promise<boolean>;
  copyInterfaces: () => Promise<void>;
};

/**
 * The choice a switch is about to apply.
 *
 * Nothing is written to the runtime until Apply: picking an option only moves
 * the pending choice. Opening the dialog seeds it from what the listener is on
 * now, so a stale manual address (the one case with no matching option) starts
 * with nothing selected instead of pretending an option is current.
 */
export function useNetworkSwitch(open: () => boolean): NetworkSwitchState {
  const engine = useEngine();
  const { t } = useI18n();
  // Memoised so an unrelated snapshot write (a transfer tick) does not hand the
  // chooser a new list and tear its rows out from under the keyboard.
  const network = createMemo(() => engine.snapshot()!.network);
  // A picked option overrides the runtime's choice until the dialog closes; an
  // untouched dialog reads the runtime directly, so it is seeded the moment it
  // opens instead of one effect later.
  const [picked, setPicked] = createSignal<NetworkChoice | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [applying, setApplying] = createSignal(false);

  // Closing forgets the proposal; opening clears the previous failure. Neither
  // happens on a rebind, which must not overwrite the option being chosen.
  // `applying` is deliberately not touched here: only the request's own finally
  // may clear it, so a reopen cannot start a second switch in flight.
  createEffect(
    () => open(),
    (isOpen) => {
      setFailure(null);
      if (!isOpen) setPicked(null);
    },
  );

  const pending = createMemo<NetworkChoice | null>(() => picked() ?? currentChoice(network()));
  const choices = createMemo(() =>
    addressChoices(network()).filter(
      (choice) => showVirtualAdapters() || !choice.option.virtual_adapter,
    ),
  );
  const dirty = createMemo(() => {
    const choice = pending();
    return choice !== null && !isCurrentChoice(network(), choice);
  });

  function chooseAuto() {
    setPicked({ mode: "auto" });
    setFailure(null);
  }

  function chooseAddress(option: InterfaceOptionView, address: string) {
    if (!option.up) return;
    setPicked(choiceForAddress(option, address));
    setFailure(null);
  }

  function reset() {
    setPicked(null);
    setFailure(null);
  }

  async function apply(): Promise<boolean> {
    const choice = pending();
    if (!choice || !dirty() || applying()) return false;
    setApplying(true);
    setFailure(null);
    try {
      if (choice.mode === "auto") {
        await engine.setNetworkSelection("auto", null, null);
      } else {
        await engine.setNetworkSelection("manual", choice.name, choice.address);
      }
      toast.success(t("network.switchApplied"));
      return true;
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      // Keep the proposal: the runtime did not move, so the same choice is what
      // the user can retry, or they can pick another option.
      setFailure(message);
      toast.error(t("network.switchFailed", { message }));
      return false;
    } finally {
      setApplying(false);
    }
  }

  async function copyInterfaces() {
    if (await copyText(interfaceReport(network()))) {
      toast.success(t("network.copiedInterfaces"));
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  return {
    network,
    choices,
    pending,
    dirty,
    failure,
    applying,
    isDown: () => isNetworkDown(network().state),
    isCurrent: (choice) => isCurrentChoice(network(), choice),
    isPending: (choice) => sameChoice(pending(), choice),
    chooseAuto,
    chooseAddress,
    reset,
    apply,
    copyInterfaces,
  };
}
