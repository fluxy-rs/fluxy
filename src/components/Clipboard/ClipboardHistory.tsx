import { For, Show } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { formatClock, shortId } from "../../lib/format";
import { ArrowDownLeft, ArrowUpRight } from "../../lib/icons";
import type { PeerSummary } from "../../bindings";
import { ClipboardPreview } from "./ClipboardPreview";

/**
 * What went across, in which direction, and what became of it.
 *
 * Only the preview, sensitivity metadata and status are kept: the interface
 * offers a summary of the exchange, not a clipboard archive. Sensitive previews
 * stay masked by default, with the raw preview reachable only by an explicit
 * reveal when the sender did not redact the content.
 */
export function ClipboardHistory() {
  const engine = useEngine();
  const { t, locale } = useI18n();

  const peers = (): PeerSummary[] => engine.snapshot()?.peers ?? [];
  const nameOf = (deviceId: string) =>
    peers().find((peer) => peer.device_id === deviceId)?.name ?? shortId(deviceId, 10);

  const history = () =>
    engine
      .clipboardShares()
      .filter(
        (share) =>
          !(
            share.direction === "received" &&
            (share.state === "offered" || share.state === "accepted")
          ),
      )
      .sort((a, b) => b.created_at_ms - a.created_at_ms)
      .slice(0, 20);
  // Key rows by offer id: a snapshot refresh replaces the share object, and
  // an explicit reveal has to survive that until the row leaves the list.
  const historyIds = () => history().map((share) => share.offer_id);
  const shareOf = (offerId: string) => history().find((share) => share.offer_id === offerId);

  return (
    <Show
      when={history().length > 0}
      fallback={
        <p class="px-4 py-3 text-label text-muted-foreground">{t("clipboard.historyEmpty")}</p>
      }
    >
      <ul class="divide-y divide-border">
        <For each={historyIds()}>
          {(offerId) => (
            <Show when={shareOf(offerId)}>
              {(share) => (
                <li class="flex items-start gap-2.5 px-4 py-2.5">
                  <span class="mt-0.5 shrink-0 text-muted-foreground" aria-hidden="true">
                    {share().direction === "sent" ? (
                      <ArrowUpRight size={13} />
                    ) : (
                      <ArrowDownLeft size={13} />
                    )}
                  </span>
                  <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span class="truncate text-body-sm">
                      {share().direction === "sent"
                        ? t("clipboard.to", { name: nameOf(share().device_id) })
                        : t("clipboard.from", { name: nameOf(share().device_id) })}
                    </span>
                    <ClipboardPreview share={share()} compact />
                  </div>
                  <span class="flex shrink-0 flex-col items-end gap-0.5">
                    <span class="rounded-full bg-muted px-1.5 py-0.5 text-micro text-muted-foreground">
                      {t(`clipboard.state.${share().state}`)}
                    </span>
                    <time class="font-mono text-micro text-muted-foreground/70">
                      {formatClock(share().created_at_ms, locale())}
                    </time>
                  </span>
                </li>
              )}
            </Show>
          )}
        </For>
      </ul>
    </Show>
  );
}
