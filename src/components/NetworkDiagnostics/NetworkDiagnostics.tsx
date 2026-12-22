import { Show } from "solid-js";

import { ShieldAlert } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { NetworkDiagnosticsFacts } from "./NetworkDiagnosticsFacts";
import { NetworkDiagnosticsHeader } from "./NetworkDiagnosticsHeader";
import { useNetworkDiagnostics } from "./useNetworkDiagnostics";

/** What the runtime decided about the network, and how to explain it to support. */
export function NetworkDiagnostics() {
  const state = useNetworkDiagnostics();
  const { t } = useI18n();

  return (
    <section
      class="overflow-hidden rounded-lg border border-border bg-card"
      aria-labelledby="network-heading"
    >
      <NetworkDiagnosticsHeader state={state} />

      <Show
        when={state.network().state === "unavailable" || state.network().state === "listener_only"}
      >
        <div class="rounded-lg bg-warning/10 px-3 py-2 text-xs text-warning">
          <ShieldAlert size={16} aria-hidden="true" />
          <p class="text-body-sm text-muted-foreground">{t("network.blocked")}</p>
        </div>
      </Show>

      <NetworkDiagnosticsFacts state={state} />
    </section>
  );
}
