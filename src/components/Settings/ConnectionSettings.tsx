import { Show } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { NetworkDiagnostics } from "../NetworkDiagnostics";
import { NetworkAdapterSettings } from "./NetworkAdapterSettings";
import { TrustedDevices } from "../TrustedDevices";

/**
 * How this machine is reachable, and who is allowed to reach it.
 *
 * The interface chooser opens from the footer at the bottom of the device list,
 * where an address is chosen while sending something. What stays here is the
 * reference: the virtual-adapter filter, the listener facts, the discovery
 * diagnostics and who is allowed to reach this machine.
 */
export function ConnectionSettings() {
  const engine = useEngine();
  const { t } = useI18n();
  const network = () => engine.snapshot()?.network;

  return (
    <>
      <Show when={network()?.state === "unavailable" || network()?.state === "listener_only"}>
        <p class="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-label text-warning">
          {t("network.blocked")}
        </p>
      </Show>
      <NetworkAdapterSettings />
      <NetworkDiagnostics />
      <Section
        id="connection-trust"
        title={t("settings.trustTitle")}
        description={t("settings.trustBody")}
      >
        <TrustedDevices bare />
      </Section>
    </>
  );
}
