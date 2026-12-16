import { Show } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { NetworkSettings } from "../NetworkSettings";
import { NetworkDiagnostics } from "../NetworkDiagnostics";
import { TrustedDevices } from "../TrustedDevices";

/**
 * How this machine is reachable, and who is allowed to reach it.
 *
 * The interface picker, the discovery counters and the trusted-device list were
 * spread across two settings routes and a page called "help". They answer one
 * question - can the other machine see me, and should it - so they sit on one
 * screen, network first because it is the one that silently breaks.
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
      <NetworkSettings />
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
