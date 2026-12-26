import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { eventName, shortId } from "../../lib/format";
import { Button } from "../../ui";
import { Copy } from "../../lib/icons";

/**
 * The identity and counters a bug report needs, in the order they get asked
 * for. Every value is read from the engine's own snapshot, so what is copied is
 * what the runtime believes, not what the page happens to have cached.
 */
export function DiagnosticsTable(props: { copied: boolean; onCopy: () => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const snapshot = () => engine.snapshot()!;
  const status = () => snapshot().status;

  return (
    <Section
      id="diag-identity"
      title={t("settings.identityTitle")}
      description={t("settings.identityBody")}
      aside={
        <Button variant="outline" size="xs" onClick={props.onCopy} icon={<Copy size={13} />}>
          {props.copied ? t("common.copied") : t("settings.copyDiagnostics")}
        </Button>
      }
    >
      <dl class="grid grid-cols-[minmax(0,7rem)_minmax(0,1fr)] gap-x-3 gap-y-1.5 px-4 py-3 text-label">
        <dt class="text-muted-foreground">{t("settings.nameLabel")}</dt>
        <dd class="truncate">{status().device_name}</dd>
        <dt class="text-muted-foreground">{t("settings.idLabel")}</dt>
        <dd class="truncate font-mono text-meta" title={status().device_id}>
          {shortId(status().device_id, 30)}
        </dd>
        <dt class="text-muted-foreground">{t("pairing.fingerprintLabel")}</dt>
        <dd class="break-all font-mono text-meta">{status().identity_fingerprint}</dd>
        <dt class="text-muted-foreground">{t("settings.protocolLabel")}</dt>
        <dd class="font-mono text-meta">v{status().protocol_version}</dd>
        <dt class="text-muted-foreground">{t("settings.portLabel")}</dt>
        <dd class="font-mono text-meta">
          {status().listen_port === 0 ? t("home.systemAssigned") : status().listen_port}
        </dd>
        <dt class="text-muted-foreground">{t("settings.dataDirLabel")}</dt>
        <dd class="truncate font-mono text-meta text-muted-foreground">{status().data_dir}</dd>
        <dt class="text-muted-foreground">{t("settings.eventSeq")}</dt>
        <dd class="font-mono text-meta">{engine.lastEvent()?.seq ?? snapshot().seq}</dd>
        <dt class="text-muted-foreground">{t("settings.snapshotVersion")}</dt>
        <dd class="font-mono text-meta">v{snapshot().snapshot_version}</dd>
        <dt class="text-muted-foreground">{t("settings.lastEvent")}</dt>
        <dd class="truncate font-mono text-meta">
          {engine.lastEvent() ? eventName(engine.lastEvent()!) : t("home.waitingEvent")}
        </dd>
      </dl>
    </Section>
  );
}
