import type { NetworkStatusView } from "../../bindings";
import { copyText, errorDetails } from "../../lib/format";
import { useI18n } from "../../i18n";
import { useEngine } from "../../state/engine";
import { toast } from "../../ui";

export interface NetworkDiagnosticsState {
  network: () => NetworkStatusView;
  statusKey: () => string;
  tone: () => "is-ready" | "is-warn" | "is-danger";
  toneClass: (tone: string) => string;
  copyDiagnostics: () => Promise<void>;
}

/** What the diagnostics panel reads, and the one action it owns. */
export function useNetworkDiagnostics(): NetworkDiagnosticsState {
  const engine = useEngine();
  const { t } = useI18n();
  const network = () => engine.snapshot()!.network;

  const statusKey = () => {
    switch (network().state) {
      case "discovering":
        return "network.stateDiscovering";
      case "listening":
        return "network.stateListening";
      case "listener_only":
        return "network.stateListenerOnly";
      case "unavailable":
        return "network.stateUnavailable";
      case "stopped":
        return "network.stateStopped";
      default:
        return "network.stateStarting";
    }
  };

  const tone = () =>
    network().state === "discovering"
      ? "is-ready"
      : network().state === "unavailable" || network().state === "stopped"
        ? "is-danger"
        : "is-warn";

  async function copyDiagnostics() {
    const status = engine.snapshot()!.status;
    // The log tail is the part a maintainer reads first; a failure to read it
    // must not stop the rest of the report from being copied.
    const logs = await engine.appLogTail(60).catch(() => []);
    const details = errorDetails(
      {
        device_id: status.device_id,
        version: status.version,
        protocol_version: status.protocol_version,
        data_dir: status.data_dir,
        network: network(),
        snapshot_version: engine.snapshot()!.snapshot_version,
        seq: engine.snapshot()!.seq,
      },
      logs,
    );
    if (await copyText(details)) {
      toast.success(t("common.copied"));
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  // Tailwind cannot see a class built from a signal, so the tones are spelled
  // out here instead of appended to a base string.
  const toneClass = (value: string) => {
    const base = "rounded-full border px-2 py-0.5 text-label";
    if (value === "is-ready") return `${base} border-success/40 bg-success/10 text-success`;
    if (value === "is-warn") return `${base} border-warning/40 bg-warning/10 text-warning`;
    if (value === "is-danger")
      return `${base} border-destructive/40 bg-destructive/10 text-destructive`;
    return `${base} border-border text-muted-foreground`;
  };

  return { network, statusKey, tone, toneClass, copyDiagnostics };
}
