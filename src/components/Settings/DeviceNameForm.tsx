import { createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Button, Input, toast } from "../../ui";
import { Check, LoaderCircle } from "../../lib/icons";
import { Section } from "../Section";

/**
 * What other devices call this one.
 *
 * The name travels in the discovery record, so saving it restarts the LAN
 * runtime and drops live connections - which is why the hint says so before the
 * button is pressed, and why the button is disabled until the value changes.
 */
export function DeviceNameForm() {
  const engine = useEngine();
  const { t } = useI18n();
  const settings = () => engine.snapshot()!.settings;
  const [name, setName] = createSignal(settings().device_name);
  const [saving, setSaving] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  const dirty = () => name().trim() !== settings().device_name;

  async function save() {
    const value = name().trim();
    if (!value) {
      setError(t("settings.deviceNameRequired"));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await engine.setDeviceName(value);
      toast.success(t("settings.deviceNameSaved"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Section
      id="general-identity"
      title={t("settings.deviceTitle")}
      description={t("settings.deviceBody")}
    >
      <form
        class="flex flex-col gap-2 px-4 py-3"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <label class="text-label font-medium text-muted-foreground" for="device-name">
          {t("settings.nameLabel")}
        </label>
        <div class="flex items-center gap-2">
          <Input
            id="device-name"
            value={name()}
            maxlength={64}
            autocomplete="off"
            spellcheck={false}
            aria-invalid={error() ? "true" : undefined}
            onInput={(value) => setName(String(value))}
            onKeyDown={(event) => {
              if (event.key === "Escape") setName(settings().device_name);
            }}
          />
          <Button
            type="submit"
            disabled={!dirty() || saving()}
            icon={saving() ? <LoaderCircle size={14} class="animate-spin" /> : <Check size={14} />}
          >
            {t("settings.deviceNameSave")}
          </Button>
        </div>
        <p class={error() ? "text-label text-destructive" : "text-label text-muted-foreground"}>
          {error() ?? t("settings.deviceNameHint")}
        </p>
      </form>
    </Section>
  );
}
