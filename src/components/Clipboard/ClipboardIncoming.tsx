import { For } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { Button } from "../../ui";
import { formatBytes } from "../../lib/format";
import { Inbox, X } from "../../lib/icons";
import type { ClipboardShareView } from "../../bindings";

/**
 * Offers that are waiting for an answer.
 *
 * The runtime sends a preview, a size, and a digest before consent. The
 * preview is the first 160 characters of the text, so a short value is already
 * visible here in full; anything beyond it only arrives once this machine
 * accepts. The card shows exactly what a person can decide from.
 */
export function ClipboardIncoming(props: {
  incoming: ClipboardShareView[];
  pending: string | null;
  secondsLeft: (expiresAt: number) => number;
  onRespond: (share: ClipboardShareView, accept: boolean) => void;
}) {
  const engine = useEngine();
  const { t } = useI18n();
  const nameOf = (deviceId: string) =>
    (engine.snapshot()?.peers ?? []).find((peer) => peer.device_id === deviceId)?.name ??
    deviceId.slice(0, 10);

  return (
    <Section
      id="clipboard-incoming"
      title={t("clipboard.incomingTitle")}
      description={t("clipboard.incomingBody")}
      aside={
        <span class="flex items-center gap-1 rounded-full bg-accent px-2 py-0.5 text-micro font-medium text-accent-foreground">
          <Inbox size={11} aria-hidden="true" />
          {props.incoming.length}
        </span>
      }
    >
      <For
        each={props.incoming}
        fallback={
          <p class="px-4 py-3 text-label text-muted-foreground">{t("clipboard.incomingEmpty")}</p>
        }
      >
        {(share) => (
          <div class="flex flex-col gap-2 border-b border-border px-4 py-3 last:border-0">
            <div class="flex items-center justify-between gap-2">
              <span class="text-body-sm font-medium">{nameOf(share.device_id)}</span>
              <span class="font-mono text-micro text-muted-foreground">
                {share.state === "offered"
                  ? t("clipboard.expiresIn", {
                      seconds: String(props.secondsLeft(share.expires_at_ms)),
                    })
                  : t("clipboard.waitingText")}
              </span>
            </div>
            <p class="line-clamp-3 rounded-md bg-muted px-2 py-1.5 text-label">
              {share.preview || t("clipboard.previewEmpty")}
            </p>
            <div class="flex items-center justify-between gap-2">
              <span class="font-mono text-micro text-muted-foreground">
                {formatBytes(share.size_bytes)}
              </span>
              <div class="flex gap-1">
                <Button
                  size="xs"
                  variant="outline"
                  disabled={props.pending === share.offer_id}
                  onClick={() => props.onRespond(share, false)}
                  icon={<X size={13} />}
                >
                  {t("clipboard.reject")}
                </Button>
                <Button
                  size="xs"
                  disabled={props.pending === share.offer_id || share.state !== "offered"}
                  onClick={() => props.onRespond(share, true)}
                >
                  {t("clipboard.accept")}
                </Button>
              </div>
            </div>
          </div>
        )}
      </For>
    </Section>
  );
}
