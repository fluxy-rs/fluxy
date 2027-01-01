import { createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { toast } from "../../ui";

function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

export function useClipboardSensitivity() {
  const engine = useEngine();
  const { t } = useI18n();
  const [saving, setSaving] = createSignal<"detect" | "redact" | null>(null);

  const detectOn = () => engine.snapshot()?.settings.clipboard_detect_sensitive ?? true;
  const redactOn = () => engine.snapshot()?.settings.clipboard_redact_sensitive ?? false;
  const redactDescription = () =>
    detectOn()
      ? t("clipboard.redactSensitiveBody")
      : `${t("clipboard.redactSensitiveBody")} ${t("clipboard.redactSensitiveDisabled")}`;

  async function toggleDetect() {
    if (saving()) return;
    setSaving("detect");
    try {
      await engine.setClipboardDetectSensitive(!detectOn());
    } catch (cause) {
      toast.error(t("clipboard.settingFailed", { message: errorText(cause) }));
    } finally {
      setSaving(null);
    }
  }

  async function toggleRedact() {
    if (saving() || !detectOn()) return;
    setSaving("redact");
    try {
      await engine.setClipboardRedactSensitive(!redactOn());
    } catch (cause) {
      toast.error(t("clipboard.settingFailed", { message: errorText(cause) }));
    } finally {
      setSaving(null);
    }
  }

  return { detectOn, redactOn, redactDescription, saving, toggleDetect, toggleRedact };
}
