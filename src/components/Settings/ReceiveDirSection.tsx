import { Show, createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { Button, toast } from "../../ui";
import { FolderOpen, LoaderCircle } from "../../lib/icons";

/**
 * Where a received file lands.
 *
 * Split out of the files settings because it is the only part that talks to the
 * file system: choosing a folder, resetting to the default, and reporting when
 * the chosen folder is no longer usable. The rest of that screen is a set of
 * switches and owns no such state.
 */
export function ReceiveDirSection() {
  const engine = useEngine();
  const { t } = useI18n();
  const [busy, setBusy] = createSignal(false);

  const settings = () => engine.snapshot()!.settings;

  async function change(pick: boolean) {
    setBusy(true);
    try {
      if (pick) {
        const picked = await engine.pickReceiveDir(t("settings.receiveChoose"));
        if (!picked) return;
        await engine.setReceiveDir(picked);
      } else {
        await engine.setReceiveDir(null);
      }
      toast.success(t("settings.receiveSaved"));
    } catch (cause) {
      toast.error(
        t("settings.receiveFailed", {
          message: cause instanceof Error ? cause.message : String(cause),
        }),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Section
      id="files-destination"
      title={t("settings.receiveTitle")}
      description={t("settings.receiveBody")}
    >
      <div class="flex items-center gap-2 px-4 py-3">
        <code
          class="min-w-0 flex-1 truncate rounded-md bg-muted px-2 py-1.5 font-mono text-label"
          title={settings().receive_dir}
        >
          {settings().receive_dir || t("settings.receiveNotChosen")}
        </code>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void change(true)}
          disabled={busy()}
          icon={busy() ? <LoaderCircle size={14} class="animate-spin" /> : <FolderOpen size={14} />}
        >
          {t("settings.receiveChoose")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void change(false)} disabled={busy()}>
          {t("settings.receiveReset")}
        </Button>
      </div>
      <Show when={engine.snapshot()?.status.platform === "android"}>
        <p class="px-4 pb-3 text-label text-muted-foreground">{t("settings.receiveMobileNote")}</p>
      </Show>
      <Show when={!settings().receive_dir_ready}>
        <p class="px-4 pb-3 text-label text-destructive">{t("settings.receiveNotReady")}</p>
      </Show>
    </Section>
  );
}
