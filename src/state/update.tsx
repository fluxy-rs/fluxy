import { createContext, useContext, onSettled, type ParentProps } from "solid-js";
import { useI18n } from "../i18n";
import { useEngine } from "./engine";
import { toast } from "../ui";
import { useSettingsUpdate, type SettingsUpdate } from "../components/useSettingsUpdate";

// Optional context: tests render the button on its own, so the default is
// `null` (Solid 2 throws on a missing provider otherwise) and useUpdate falls
// back to a shared instance.
const UpdateContext = createContext<SettingsUpdate | null>(null);

/// One update state for the whole window.
///
/// The sidebar badge, the settings section and the launch check all read the
/// same signals: two independent copies would disagree the moment one of them
/// starts a download.
export function UpdateProvider(props: ParentProps) {
  const engine = useEngine();
  const { t } = useI18n();
  const update = useSettingsUpdate();

  onSettled(() => {
    // Both platforms install updates: the desktop through the updater plugin,
    // Android through the system installer once the APK is verified.
    // A failed check at launch stays silent on purpose - the user did not ask
    // for it, and a toast about being offline is noise.
    if (!engine.desktop) return;
    void update.check({ background: true }).then((found) => {
      if (!found) return;
      toast.info(t("settings.update.foundToast", { version: found.version }), {
        action: { label: t("settings.update.install"), onClick: () => void update.install() },
        duration: 12_000,
      });
    });
  });

  return <UpdateContext value={update}>{props.children}</UpdateContext>;
}

/// Shared state when the app is running.
///
/// Components are also rendered on their own in tests, where the provider is
/// absent; a single fallback instance keeps them working and behaves the same,
/// minus the launch check that only the provider performs.
let fallback: SettingsUpdate | null = null;

export function useUpdate(): SettingsUpdate {
  const shared = useContext(UpdateContext);
  if (shared) return shared;
  fallback ??= useSettingsUpdate();
  return fallback;
}
