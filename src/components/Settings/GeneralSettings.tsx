import { For } from "solid-js";
import { Switch } from "@neut/ui/components/switch";
import { useEngine } from "../../state/engine";
import { useI18n, type Locale } from "../../i18n";
import { useTheme, type ThemePreference } from "../../theme";
import { Row, Section } from "../Section";
import { toast } from "../../ui";
import { createSignal } from "solid-js";
import { ariaBoolean } from "../../lib/aria";
import { DeviceNameForm } from "./DeviceNameForm";

const THEMES: Array<[ThemePreference, string]> = [
  ["system", "settings.themeSystem"],
  ["light", "settings.themeLight"],
  ["dark", "settings.themeDark"],
];

const LOCALES: Array<[Locale, string]> = [
  ["zh-CN", "settings.languageZh"],
  ["en", "settings.languageEn"],
];

/**
 * The settings that describe this install rather than its network: what it is
 * called, how it looks, what language it speaks, and whether it starts with the
 * machine.
 */
export function GeneralSettings() {
  const engine = useEngine();
  const { t, locale, setLocale } = useI18n();
  const theme = useTheme();
  const settings = () => engine.snapshot()!.settings;
  const [saving, setSaving] = createSignal<string | null>(null);

  /** One switch at a time: the engine persists each one separately. */
  async function toggle(key: "notifications" | "autostart" | "debugLogging") {
    if (saving()) return;
    setSaving(key);
    try {
      if (key === "notifications") await engine.setNotifications(!settings().notifications);
      else if (key === "debugLogging") await engine.setDebugLogging(!settings().debug_logging);
      else await engine.setAutostart(!settings().autostart);
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(null);
    }
  }

  return (
    <>
      <DeviceNameForm />

      <Section id="general-appearance" title={t("settings.appearanceTitle")}>
        <Row label={t("settings.themeLabel")} description={t("settings.themeBody")}>
          <Segmented
            label={t("settings.appearanceTitle")}
            options={THEMES.map(([value, key]) => [value, t(key)])}
            value={theme.preference()}
            onSelect={(value) => theme.setPreference(value as ThemePreference)}
          />
        </Row>
        <Row label={t("settings.languageTitle")} description={t("settings.languageBody")}>
          <Segmented
            label={t("settings.languageTitle")}
            options={LOCALES.map(([value, key]) => [value, t(key)])}
            value={locale()}
            onSelect={(value) => setLocale(value as Locale)}
          />
        </Row>
      </Section>

      <Section
        id="general-startup"
        title={t("settings.startupTitle")}
        description={t("settings.startupBody")}
      >
        <Row
          label={t("settings.notificationsToggle")}
          description={t("settings.notificationsBody")}
        >
          <Switch
            checked={settings().notifications}
            aria-label={t("settings.notificationsToggle")}
            disabled={saving() === "notifications"}
            onCheckedChange={() => void toggle("notifications")}
          />
        </Row>
        <Row
          label={t("settings.autostartToggle")}
          description={
            <span class="block max-w-88 truncate font-mono" title={settings().autostart_location}>
              {settings().autostart_location || t("settings.autostartBody")}
            </span>
          }
        >
          <Switch
            checked={settings().autostart}
            aria-label={t("settings.autostartToggle")}
            disabled={saving() === "autostart"}
            onCheckedChange={() => void toggle("autostart")}
          />
        </Row>
        <Row label={t("settings.debugLoggingToggle")} description={t("settings.debugLoggingBody")}>
          <Switch
            checked={settings().debug_logging}
            aria-label={t("settings.debugLoggingToggle")}
            disabled={saving() === "debugLogging"}
            onCheckedChange={() => void toggle("debugLogging")}
          />
        </Row>
      </Section>
    </>
  );
}

/** A small set of alternatives where the chosen one is the label. */
export function Segmented(props: {
  label: string;
  value: string;
  options: Array<[string, string]>;
  onSelect: (value: string) => void;
}) {
  return (
    <div class="flex flex-wrap gap-1" role="group" aria-label={props.label}>
      <For each={props.options}>
        {([value, label]) => (
          <button
            type="button"
            class={[
              "rounded-md border px-2.5 py-1 text-label transition-colors",
              props.value === value
                ? "border-primary bg-primary text-primary-foreground"
                : "border-border text-muted-foreground hover:bg-muted hover:text-foreground",
            ]}
            aria-pressed={ariaBoolean(props.value === value)}
            onClick={() => props.onSelect(value)}
          >
            {label}
          </button>
        )}
      </For>
    </div>
  );
}
