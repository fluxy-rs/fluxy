import { createSignal } from "solid-js";
import type { ClipboardManualMark, ClipboardShareView } from "../../bindings";
import { useI18n } from "../../i18n";
import { useEngine } from "../../state/engine";
import { toast } from "../../ui";

function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

/**
 * Send and respond orchestration for the clipboard pane.
 *
 * The sensitive-preview hint belongs to the send lifecycle: it depends on the
 * share the engine returns, not on the button that started the request. The
 * shared pending signal keeps the pane's actions disabled while one is in flight.
 */
export function useClipboardPaneActions() {
  const engine = useEngine();
  const { t } = useI18n();
  const [pending, setPending] = createSignal<string | null>(null);
  const [markingCurrent, setMarkingCurrent] = createSignal(false);

  const nameOf = (deviceId: string) =>
    (engine.snapshot()?.peers ?? []).find((peer) => peer.device_id === deviceId)?.name ??
    deviceId.slice(0, 10);

  async function send(deviceId: string) {
    setPending(deviceId);
    try {
      const share = await engine.shareClipboard(deviceId);
      toast.success(t("clipboard.sentToast", { name: nameOf(deviceId) }));
      if (share.sensitivity !== "normal" || share.content_redacted) {
        toast.info(t("clipboard.sensitivePreviewHidden"));
      }
    } catch (cause) {
      toast.error(t("clipboard.sendFailed", { message: errorText(cause) }));
    } finally {
      setPending(null);
    }
  }

  async function markCurrent(mark: ClipboardManualMark) {
    if (markingCurrent()) return;
    setMarkingCurrent(true);
    try {
      await engine.markClipboardCurrent(mark);
      toast.success(
        t(
          mark === "sensitive"
            ? "clipboard.markCurrentSensitiveDone"
            : "clipboard.markCurrentNotSensitiveDone",
        ),
      );
    } catch (cause) {
      toast.error(t("clipboard.markCurrentFailed", { message: errorText(cause) }));
    } finally {
      setMarkingCurrent(false);
    }
  }

  async function respond(share: ClipboardShareView, accept: boolean) {
    setPending(share.offer_id);
    try {
      if (accept) {
        await engine.acceptClipboard(share.device_id, share.offer_id);
        toast.success(t("clipboard.acceptedToast", { name: nameOf(share.device_id) }));
      } else {
        await engine.rejectClipboard(share.device_id, share.offer_id);
        toast.success(t("clipboard.rejectedToast", { name: nameOf(share.device_id) }));
      }
    } catch (cause) {
      toast.error(t("clipboard.actionFailed", { message: errorText(cause) }));
    } finally {
      setPending(null);
    }
  }

  return { pending, markingCurrent, send, respond, markCurrent };
}
