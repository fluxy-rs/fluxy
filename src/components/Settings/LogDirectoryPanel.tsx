import { createSignal } from "solid-js";
import { FolderOpen } from "../../lib/icons";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Button, toast } from "../../ui";

/**
 * Desktop counterpart to the phone's log reader.
 *
 * The rotating files stay on disk where a maintainer can read or attach them;
 * the app opens their directory rather than duplicating a log viewer in the
 * WebView.
 */
export function LogDirectoryPanel() {
  const engine = useEngine();
  const { t } = useI18n();
  const [opening, setOpening] = createSignal(false);

  async function open() {
    setOpening(true);
    try {
      await engine.openLogDir();
    } catch (cause) {
      toast.error(
        t("settings.openLogDirFailed", {
          message: cause instanceof Error ? cause.message : String(cause),
        }),
      );
    } finally {
      setOpening(false);
    }
  }

  return (
    <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5">
      <p class="min-w-0 flex-1 text-label text-muted-foreground">{t("settings.logDirHint")}</p>
      <Button
        variant="outline"
        size="sm"
        onClick={() => void open()}
        disabled={opening()}
        icon={<FolderOpen size={14} />}
      >
        {t("settings.openLogDir")}
      </Button>
    </div>
  );
}
