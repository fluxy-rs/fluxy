import { For, Show } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { Button } from "../../ui";
import { formatBytes } from "../../lib/format";
import { Inbox, X } from "../../lib/icons";
import type { ClipboardShareView } from "../../bindings";
import { ClipboardPreview } from "./ClipboardPreview";

/**
 * Offers that are waiting for an answer.
 *
 * The runtime sends a preview, a size, and a digest before consent. Sensitive
 * text arrives as a masked preview with its sensitivity badge; an explicit
 * reveal uses the separate raw preview and never changes the payload. Anything
 * beyond the preview only arrives once this machine accepts.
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
  // Rows are keyed by offer id, not by object identity: accepting or a
  // snapshot refresh replaces the share object, and the preview's reveal
  // state must survive that until the row leaves the list.
  const incomingIds = () => props.incoming.map((share) => share.offer_id);
  const shareOf = (offerId: string) => props.incoming.find((share) => share.offer_id === offerId);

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
        each={incomingIds()}
        fallback={
          <p class="px-4 py-3 text-label text-muted-foreground">{t("clipboard.incomingEmpty")}</p>
        }
      >
        {(offerId) => (
          <Show when={shareOf(offerId)}>
            {(share) => (
              <div class="flex flex-col gap-2 border-b border-border px-4 py-3 last:border-0">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-body-sm font-medium">{nameOf(share().device_id)}</span>
                  <span class="font-mono text-micro text-muted-foreground">
                    {share().state === "offered"
                      ? t("clipboard.expiresIn", {
                          seconds: String(props.secondsLeft(share().expires_at_ms)),
                        })
                      : t("clipboard.waitingText")}
                  </span>
                </div>
                <ClipboardPreview share={share()} />
                <div class="flex items-center justify-between gap-2">
                  <span class="font-mono text-micro text-muted-foreground">
                    {formatBytes(share().size_bytes)}
                  </span>
                  <div class="flex gap-1">
                    <Button
                      size="xs"
                      variant="outline"
                      disabled={props.pending === share().offer_id}
                      onClick={() => props.onRespond(share(), false)}
                      icon={<X size={13} />}
                    >
                      {t("clipboard.reject")}
                    </Button>
                    <Button
                      size="xs"
                      disabled={props.pending === share().offer_id || share().state !== "offered"}
                      onClick={() => props.onRespond(share(), true)}
                    >
                      {t("clipboard.accept")}
                    </Button>
                  </div>
                </div>
              </div>
            )}
          </Show>
        )}
      </For>
    </Section>
  );
}
