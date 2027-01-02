import { Switch } from "@neut/ui/components/switch";
import { useI18n } from "../../i18n";
import { Row, Section } from "../Section";
import { ClipboardReports } from "./ClipboardReports";
import { ClipboardRules } from "./ClipboardRules";
import { useClipboardSensitivity } from "./useClipboardSensitivity";

/**
 * Sensitive-content settings: detection and preview masking, send-time
 * redaction, and the local false-positive report file.
 */
export function ClipboardSensitivity() {
  const { t } = useI18n();
  const settings = useClipboardSensitivity();

  return (
    <Section
      id="clipboard-sensitive"
      title={t("clipboard.sensitiveTitle")}
      description={t("clipboard.sensitiveBody")}
    >
      <Row
        label={t("clipboard.detectSensitiveLabel")}
        description={t("clipboard.detectSensitiveBody")}
      >
        <Switch
          checked={settings.detectOn()}
          aria-label={t("clipboard.detectSensitiveLabel")}
          disabled={settings.saving() !== null}
          onCheckedChange={() => void settings.toggleDetect()}
        />
      </Row>
      <Row label={t("clipboard.redactSensitiveLabel")} description={settings.redactDescription()}>
        <Switch
          checked={settings.redactOn()}
          aria-label={t("clipboard.redactSensitiveLabel")}
          disabled={settings.saving() !== null || !settings.detectOn()}
          onCheckedChange={() => void settings.toggleRedact()}
        />
      </Row>
      <ClipboardRules />
      <ClipboardReports />
    </Section>
  );
}
