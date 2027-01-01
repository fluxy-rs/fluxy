import { createSignal, onCleanup } from "solid-js";
import { useI18n } from "../../i18n";
import { useEngine } from "../../state/engine";
import { Section } from "../Section";
import { toast } from "../../ui";
import { ClipboardPolicyList } from "./ClipboardPolicyList";
import { ClipboardHistory } from "./ClipboardHistory";
import { ClipboardSend } from "./ClipboardSend";
import { ClipboardIncoming } from "./ClipboardIncoming";
import { ClipboardAutoSend } from "./ClipboardAutoSend";
import { ClipboardSensitivity } from "./ClipboardSensitivity";
import type { ClipboardShareView } from "../../bindings";

/**
 * The clipboard, as a two-way channel.
 *
 * It is not part of a conversation because it is not addressed to one: the
 * runtime offers what you copied to every online trusted device and lets each
 * of them decide. So this is the one section about a channel rather than a peer.
 *
 * Nothing here changes the clipboard without being asked. Auto-apply is a
 * per-device decision, and auto-send is behind a confirmation, because both move
 * text between machines without a further gesture.
 */
export function ClipboardPane() {
  const engine = useEngine();
  const { t } = useI18n();
  const [pending, setPending] = createSignal<string | null>(null);
  const [now, setNow] = createSignal(Date.now());

  const timer = window.setInterval(() => setNow(Date.now()), 1000);
  onCleanup(() => window.clearInterval(timer));

  const nameOf = (deviceId: string) =>
    (engine.snapshot()?.peers ?? []).find((peer) => peer.device_id === deviceId)?.name ??
    deviceId.slice(0, 10);

  const incoming = (): ClipboardShareView[] =>
    engine
      .clipboardShares()
      .filter(
        (share) =>
          share.direction === "received" &&
          (share.state === "offered" || share.state === "accepted"),
      )
      .sort((a, b) => b.created_at_ms - a.created_at_ms);

  async function send(deviceId: string) {
    setPending(deviceId);
    try {
      const share = await engine.shareClipboard(deviceId);
      toast.success(t("clipboard.sentToast", { name: nameOf(deviceId) }));
      if (share.sensitivity !== "normal" || share.content_redacted) {
        toast.info(t("clipboard.sensitivePreviewHidden"));
      }
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      toast.error(t("clipboard.sendFailed", { message }));
    } finally {
      setPending(null);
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
      const message = cause instanceof Error ? cause.message : String(cause);
      toast.error(t("clipboard.actionFailed", { message }));
    } finally {
      setPending(null);
    }
  }

  const secondsLeft = (expiresAt: number) => Math.max(0, Math.ceil((expiresAt - now()) / 1000));

  return (
    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div class="flex flex-col gap-3 p-3">
        <ClipboardSend pending={pending()} onSend={(deviceId) => void send(deviceId)} />
        <ClipboardIncoming
          incoming={incoming()}
          pending={pending()}
          secondsLeft={secondsLeft}
          onRespond={(share, accept) => void respond(share, accept)}
        />
        <Section
          id="clipboard-policy"
          title={t("clipboard.policyTitle")}
          description={t("clipboard.policyBody")}
        >
          <ClipboardPolicyList />
        </Section>
        <ClipboardAutoSend />
        <ClipboardSensitivity />
        <Section
          id="clipboard-history"
          title={t("clipboard.historyTitle")}
          description={t("clipboard.historyBody")}
        >
          <ClipboardHistory />
        </Section>
      </div>
    </div>
  );
}
