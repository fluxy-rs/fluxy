import { createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Row, Section } from "../Section";
import { Button, Dialog, toast } from "../../ui";
import { Switch } from "@neut/ui/components/switch";

/**
 * Whether the clipboard is sent as you copy, rather than when you say so.
 *
 * Turning it on is a confirmation, not a toggle: it is the one setting in the
 * app that makes it act without a gesture, so it states what will happen in a
 * sentence and asks once. Turning it off is immediate.
 */
export function ClipboardAutoSend() {
  const engine = useEngine();
  const { t } = useI18n();
  const [confirmOpen, setConfirmOpen] = createSignal(false);
  const [saving, setSaving] = createSignal(false);

  const on = () => Boolean(engine.snapshot()?.settings.auto_clipboard);

  async function toggle() {
    setSaving(true);
    try {
      await engine.setAutoClipboard(!on());
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Section
      id="clipboard-auto"
      title={t("clipboard.autoSendLabel")}
      description={t("clipboard.autoSendBody")}
    >
      <Row
        label={t("clipboard.autoSendToggle")}
        description={on() ? t("clipboard.autoSendOn") : t("clipboard.autoSendOff")}
      >
        <Switch
          checked={on()}
          aria-label={t("clipboard.autoSendLabel")}
          disabled={saving()}
          onCheckedChange={() => {
            if (on()) void toggle();
            else setConfirmOpen(true);
          }}
        />
      </Row>

      <Dialog
        open={confirmOpen()}
        onOpenChange={setConfirmOpen}
        title={t("clipboard.autoConfirmTitle")}
        description={t("clipboard.autoConfirmBody")}
        width="sm"
        footer={
          <>
            <Button variant="outline" onClick={() => setConfirmOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              onClick={() => {
                setConfirmOpen(false);
                void toggle();
              }}
            >
              {t("clipboard.autoConfirm")}
            </Button>
          </>
        }
      >
        <p class="text-label text-muted-foreground">{t("clipboard.autoConfirmNote")}</p>
      </Dialog>
    </Section>
  );
}
