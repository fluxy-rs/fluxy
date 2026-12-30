import { Show, createSignal, onSettled } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { toast } from "../../ui";
import { LogPanel } from "../LogPanel";
import { ShieldAlert } from "../../lib/icons";
import { copyText, errorDetails, eventName } from "../../lib/format";
import { DiagnosticsTable } from "./DiagnosticsTable";
import { IdentityRotate } from "./IdentityRotate";
import { LogDirectoryPanel } from "./LogDirectoryPanel";

/**
 * Everything a bug report needs, in one place.
 *
 * The previous build had a diagnostics panel inside Advanced settings, a second
 * one inside Help, and two buttons called "copy diagnostics" that produced
 * different payloads. One panel, one payload, plus the one action that belongs
 * to identity rather than discovery.
 */
export function DiagnosticsSettings() {
  const engine = useEngine();
  const { t } = useI18n();
  const [lanDenied, setLanDenied] = createSignal(false);
  const [copied, setCopied] = createSignal(false);

  const snapshot = () => engine.snapshot()!;

  onSettled(() => {
    void (async () => {
      try {
        setLanDenied(!(await engine.localNetworkGranted()));
      } catch {
        // Older platforms have no such permission; nothing to report.
      }
    })();
  });

  const diagnostics = (logs: string[]) =>
    errorDetails(
      {
        version: snapshot().status.version,
        device_id: snapshot().status.device_id,
        protocol_version: snapshot().status.protocol_version,
        platform: snapshot().status.platform,
        listen_port: snapshot().status.listen_port,
        data_dir: snapshot().status.data_dir,
        network: snapshot().network,
        autostart: snapshot().settings.autostart,
        snapshot_version: snapshot().snapshot_version,
        seq: snapshot().seq,
        events_received: engine.eventCount(),
        latest_event: engine.lastEvent()
          ? {
              name: eventName(engine.lastEvent()!),
              seq: engine.lastEvent()!.seq,
              emitted_at_ms: engine.lastEvent()!.emitted_at_ms,
            }
          : null,
      },
      logs,
    );

  async function copyDiagnostics() {
    // The log is the part a maintainer reads first; a failure to read it must
    // not stop the rest of the report from being copied.
    const logs = await engine.appLogTail(60).catch(() => []);
    if (await copyText(diagnostics(logs))) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
      toast.success(t("common.copied"));
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  return (
    <>
      <DiagnosticsTable copied={copied()} onCopy={() => void copyDiagnostics()} />

      <Show when={lanDenied()}>
        <Section id="diag-lan" title={t("settings.lanTitle")} tone="warning">
          <div class="flex items-start gap-2 px-4 py-3 text-label">
            <ShieldAlert size={16} class="mt-0.5 shrink-0 text-warning" aria-hidden="true" />
            <div>
              <p>{t("settings.lanBody")}</p>
              <p class="text-muted-foreground">{t("settings.lanFix")}</p>
            </div>
          </div>
        </Section>
      </Show>

      <Section
        id="diag-log"
        title={t("settings.logTitle")}
        description={engine.mobile() ? t("settings.logBody") : t("settings.logDirBody")}
      >
        <Show when={engine.mobile()} fallback={<LogDirectoryPanel />}>
          <LogPanel />
        </Show>
      </Section>

      <IdentityRotate />
    </>
  );
}
