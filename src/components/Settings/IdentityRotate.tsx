import { createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { Button, Dialog, toast } from "../../ui";
import { LoaderCircle, RotateCcw } from "../../lib/icons";

/**
 * Replacing this device's identity.
 *
 * The one action in Settings that cannot be undone and breaks every pairing at
 * once, so it is behind a confirmation that says exactly that. It lives in
 * Diagnostics because it is a repair, not a preference.
 */
export function IdentityRotate() {
  const engine = useEngine();
  const { t } = useI18n();
  const [open, setOpen] = createSignal(false);
  const [busy, setBusy] = createSignal(false);

  async function rotate() {
    setBusy(true);
    try {
      await engine.rotate();
      toast.success(t("settings.rotateSuccess"));
      setOpen(false);
    } catch (cause) {
      toast.error(
        t("settings.rotateFailure", {
          message: cause instanceof Error ? cause.message : String(cause),
        }),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Section
      id="diag-rotate"
      title={t("settings.rotateTitle")}
      description={t("settings.rotateBody")}
      tone="warning"
    >
      <div class="flex items-center justify-between gap-3 px-4 py-3">
        <p class="text-label text-muted-foreground">{t("settings.rotateWarning")}</p>
        <Button
          variant="destructive"
          size="sm"
          onClick={() => setOpen(true)}
          icon={<RotateCcw size={14} />}
        >
          {t("settings.rotateButton")}
        </Button>
      </div>

      <Dialog
        open={open()}
        onOpenChange={setOpen}
        title={t("settings.rotateDialogTitle")}
        description={t("settings.rotateDialogBody")}
        width="sm"
        footer={
          <>
            <Button variant="outline" onClick={() => setOpen(false)} disabled={busy()}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => void rotate()}
              disabled={busy()}
              icon={
                busy() ? <LoaderCircle size={14} class="animate-spin" /> : <RotateCcw size={14} />
              }
            >
              {t("settings.rotateConfirm")}
            </Button>
          </>
        }
      >
        <p class="text-label text-destructive">{t("settings.rotateWarning")}</p>
      </Dialog>
    </Section>
  );
}
