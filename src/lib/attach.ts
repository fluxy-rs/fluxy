import type { RegisteredFileView } from "../bindings";
import type { useI18n } from "../i18n";
import type { useEngine } from "../state/engine";
import { toast } from "../ui";

type Engine = ReturnType<typeof useEngine>;
type Translator = ReturnType<typeof useI18n>["t"];

/// Attach files to a conversation/device using the platform picker.
///
/// A phone has no file dialog the desktop UI can drive, so it uses the platform
/// multi-select picker and gets descriptors back; the desktop opens its own.
/// The platform decides this, not the IPC bridge: both builds expose
/// __TAURI_INTERNALS__, so engine.desktop is true on Android too.
export async function attachFiles(engine: Engine, t: Translator, deviceId: string) {
  const onAndroid = engine.snapshot()?.status.platform === "android";
  const files: RegisteredFileView[] = onAndroid
    ? await engine.pickSourceFiles()
    : await engine.pickFiles(t("chat.attachTitle"));
  if (files.length === 0) return;
  await engine.startTransfers(
    deviceId,
    files.map((file) => file.file_id),
  );
  toast.success(
    files.length === 1
      ? t("chat.attachSent", { name: files[0].name })
      : t("chat.attachSentMany", { count: files.length }),
  );
}
