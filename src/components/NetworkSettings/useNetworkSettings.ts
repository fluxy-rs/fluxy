import { createEffect, createMemo, createSignal, untrack } from "solid-js";

import type { InterfaceOptionView, NetworkStatusView } from "../../bindings";
import { copyText } from "../../lib/format";
import { useI18n } from "../../i18n";
import { useEngine } from "../../state/engine";
import { toast } from "../../ui";
import { interfaceReport, rebindReport } from "./NetworkSettings.utils";

export type NetworkMode = "auto" | "manual";

type Engine = ReturnType<typeof useEngine>;

/** Platform interface classes, as the backend names them. */
const KIND_KEYS: Record<string, string> = {
  ethernet: "network.kindEthernet",
  wireless: "network.kindWireless",
  tunnel: "network.kindTunnel",
  loopback: "network.kindLoopback",
  point_to_point: "network.kindPointToPoint",
  other: "network.kindOther",
};

/** Why the picker chose the active address. */
const SOURCE_KEYS: Record<string, string> = {
  default_route: "network.sourceDefaultRoute",
  private_address: "network.sourcePrivateAddress",
  first_available: "network.sourceFirstAvailable",
  loopback: "network.sourceLoopback",
  manual: "network.sourceManual",
};

type Selection = {
  network: () => NetworkStatusView;
  mode: () => NetworkMode;
  interfaceName: () => string | null;
  address: () => string | null;
  failure: () => string | null;
  setFailure: (message: string | null) => void;
  clearFailure: () => void;
  isDown: () => boolean;
  activeOption: () => InterfaceOptionView | null;
  selectedOption: () => InterfaceOptionView | null;
  dirty: () => boolean;
  chooseMode: (next: NetworkMode) => void;
  chooseInterface: (option: InterfaceOptionView) => void;
  chooseAddress: (value: string) => void;
  seed: () => void;
  kindKey: (kind: string) => string;
  sourceKey: (source: string) => string;
  isCurrent: (option: InterfaceOptionView) => boolean;
  isSelected: (option: InterfaceOptionView) => boolean;
};

type Actions = {
  apply: () => Promise<void>;
  copyInterfaces: () => Promise<void>;
  interfaceText: () => string;
  rebindText: () => string;
};

export type NetworkSettingsState = Selection & Actions;

/** The proposal the panel edits: mode, interface and address, plus dirty. */
function useNetworkSelection(engine: Engine): Selection {
  const network = () => engine.snapshot()!.network;
  const [mode, setMode] = createSignal<NetworkMode>("auto");
  const [interfaceName, setInterfaceName] = createSignal<string | null>(null);
  const [address, setAddress] = createSignal<string | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);

  const isDown = () => network().state === "unavailable" || network().state === "stopped";
  const activeOption = createMemo(
    () =>
      network().interface_options.find(
        (option) =>
          network().interface_index !== null && option.index === network().interface_index,
      ) ??
      network().interface_options.find((option) => option.recommended) ??
      null,
  );
  const selectedOption = createMemo(
    () => network().interface_options.find((option) => option.name === interfaceName()) ?? null,
  );
  const dirty = createMemo(() => {
    if (mode() !== network().selection_mode) return true;
    if (mode() === "auto") return false;
    const option = selectedOption();
    if (!option) return false;
    if (option.index !== network().interface_index) return true;
    const chosen = address();
    return chosen !== null && chosen !== network().local_address;
  });

  // Called from the effect's apply phase; activeOption is untracked because the
  // compute above already tracks everything seed depends on.
  function seed() {
    setMode(network().selection_mode === "manual" ? "manual" : "auto");
    const option = untrack(activeOption);
    setInterfaceName(option?.name ?? null);
    setAddress(network().local_address ?? option?.addresses[0] ?? null);
  }

  // The first run seeds unconditionally; later runs adopt a selection the
  // runtime moved on its own, never overwriting a change the user has not
  // applied yet.
  let seeded = false;
  createEffect(
    () =>
      network().selection_mode +
      "|" +
      String(network().interface_index) +
      "|" +
      (network().local_address ?? ""),
    () => {
      if (seeded && untrack(dirty)) return;
      seeded = true;
      seed();
    },
  );

  function chooseMode(next: NetworkMode) {
    setMode(next);
    setFailure(null);
    if (next === "manual" && !selectedOption()) {
      const option = activeOption();
      if (option) {
        setInterfaceName(option.name);
        setAddress(option.addresses[0] ?? null);
      }
    }
  }

  return {
    network,
    mode,
    interfaceName,
    address,
    failure,
    setFailure,
    clearFailure: () => setFailure(null),
    isDown,
    activeOption,
    selectedOption,
    dirty,
    chooseMode,
    chooseInterface: (option) => {
      setInterfaceName(option.name);
      setAddress(option.addresses[0] ?? null);
      setFailure(null);
    },
    chooseAddress: (value) => {
      setAddress(value);
      setFailure(null);
    },
    seed,
    kindKey: (kind) => KIND_KEYS[kind] ?? "network.kindOther",
    sourceKey: (source) => SOURCE_KEYS[source] ?? "network.sourceFirstAvailable",
    isCurrent: (option) => option.index === network().interface_index,
    isSelected: (option) => mode() === "manual" && option.name === interfaceName(),
  };
}

/** Applying the proposal, and the two support reports beside it. */
function useNetworkActions(engine: Engine, selection: Selection): Actions {
  const { t, locale } = useI18n();

  async function apply() {
    selection.clearFailure();
    try {
      await engine.setNetworkSelection(
        selection.mode(),
        selection.mode() === "manual" ? selection.interfaceName() : null,
        selection.mode() === "manual" ? selection.address() : null,
      );
      toast.success(t("network.switchApplied"));
      selection.seed();
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      // Keep the panel in the state the user chose: the runtime did not move, so
      // the proposed selection is still the fix they can retry or adjust.
      selection.setFailure(message);
      toast.error(t("network.switchFailed", { message }));
    }
  }

  const interfaceText = () => interfaceReport(selection.network());

  async function copyInterfaces() {
    if (await copyText(interfaceText())) {
      toast.success(t("network.copiedInterfaces"));
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  return {
    apply,
    copyInterfaces,
    interfaceText,
    rebindText: () => rebindReport(selection.network(), t, locale()),
  };
}

/**
 * Interface selection state for the settings panel. The runtime owns the actual
 * binding; this hook only proposes a selection, explains what the runtime chose,
 * and keeps a failed apply visible so it can be retried or adjusted.
 */
export function useNetworkSettings(): NetworkSettingsState {
  const engine = useEngine();
  const selection = useNetworkSelection(engine);
  return { ...selection, ...useNetworkActions(engine, selection) };
}
