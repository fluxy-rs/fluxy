import { createSignal } from "solid-js";
import { Switch } from "@neut/ui/components/switch";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Row, Section } from "../Section";
import { toast } from "../../ui";
import { Segmented } from "./GeneralSettings";
import { ReceiveDirSection } from "./ReceiveDirSection";

/**
 * What this device does with the files it receives.
 *
 * Three decisions, all of which used to be on a general settings page next to
 * the theme picker: where files land, whether they are accepted without asking,
 * and how many travel at once. They belong together because each one changes
 * the answer to the other two. The folder picker lives in its own component -
 * it is the only part here that opens a native dialog.
 */
export function FilesSettings() {
  const engine = useEngine();
  const { t } = useI18n();
  const settings = () => engine.snapshot()!.settings;
  const [saving, setSaving] = createSignal<string | null>(null);

  async function toggleAutoAccept() {
    setSaving("accept");
    try {
      await engine.setAutoAccept(!settings().auto_accept_transfers);
    } catch (cause) {
      toast.error(
        t("settings.autoAcceptFailed", {
          message: cause instanceof Error ? cause.message : String(cause),
        }),
      );
    } finally {
      setSaving(null);
    }
  }

  async function setConcurrency(limit: number) {
    setSaving("concurrency");
    try {
      await engine.setTransferConcurrency(limit);
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(null);
    }
  }

  const concurrency = () => [1, 2, 3, 4];

  return (
    <>
      <ReceiveDirSection />

      <Section
        id="files-receiving"
        title={t("settings.receivingTitle")}
        description={t("settings.receivingBody")}
      >
        <Row label={t("settings.autoAcceptToggle")} description={t("settings.autoAcceptBody")}>
          <Switch
            checked={settings().auto_accept_transfers}
            aria-label={t("settings.autoAcceptToggle")}
            disabled={saving() === "accept"}
            onCheckedChange={() => void toggleAutoAccept()}
          />
        </Row>
        <Row
          label={t("settings.concurrencyLabel")}
          description={t("settings.concurrencyBody", { count: settings().max_active_transfers })}
        >
          <Segmented
            label={t("settings.concurrencyLabel")}
            value={String(settings().max_active_transfers)}
            options={concurrency().map(
              (limit) => [String(limit), String(limit)] as [string, string],
            )}
            onSelect={(value) => void setConcurrency(Number(value))}
          />
        </Row>
      </Section>
    </>
  );
}
