import { useI18n } from "../../i18n";
import { NetworkAddressPicker } from "./NetworkAddressPicker";
import { NetworkApplyBar } from "./NetworkApplyBar";
import { NetworkGuidance } from "./NetworkGuidance";
import { NetworkInterfaceTable } from "./NetworkInterfaceTable";
import { NetworkModePicker } from "./NetworkModePicker";
import { NetworkStatusHeader } from "./NetworkStatusHeader";
import { useNetworkSettings } from "./useNetworkSettings";

/**
 * Interface selection and its diagnostics. The runtime owns the actual binding;
 * this panel proposes a selection, explains what the runtime chose, and turns a
 * failure into an actionable next step. Switching drops sessions, so every apply
 * goes through a confirmation that says so.
 */
export function NetworkSettings() {
  const state = useNetworkSettings();
  const { t } = useI18n();

  return (
    <section
      class="overflow-hidden rounded-lg border border-border bg-card"
      aria-labelledby="network-settings-heading"
    >
      <NetworkStatusHeader state={state} />
      <NetworkGuidance state={state} />
      <NetworkModePicker state={state} />
      <NetworkInterfaceTable state={state} />
      <NetworkAddressPicker state={state} />

      <dl class="grid grid-cols-[10rem_minmax(0,1fr)] gap-x-4 gap-y-2 px-4 py-3 text-sm">
        <div>
          <dt>{t("network.listenAddr")}</dt>
          <dd class="font-mono text-xs">{state.network().listen_addr ?? t("network.none")}</dd>
        </div>
        <div>
          <dt>{t("network.rebindLabel")}</dt>
          <dd class="font-mono text-xs">{state.rebindText()}</dd>
        </div>
      </dl>

      <NetworkApplyBar state={state} />
    </section>
  );
}
