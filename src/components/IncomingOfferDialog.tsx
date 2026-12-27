import { For, Show } from "solid-js";
import { Check, X } from "../lib/icons";
import { useI18n } from "../i18n";
import { Button, Dialog } from "../ui";
import { formatBytes } from "../lib/format";
import type { TransferSummary } from "../bindings";
import { useIncomingOfferPrompt } from "./useIncomingOfferPrompt";

/** One file in the batch list; its numbers never change while the prompt is up. */
function offerRow(offer: TransferSummary) {
  return (
    <li class="flex items-center justify-between gap-3 rounded-md bg-muted/50 px-2.5 py-1.5">
      <span class="min-w-0 flex-1 truncate text-body">{offer.file_name}</span>
      <span class="shrink-0 font-mono text-label text-muted-foreground">
        {formatBytes(offer.bytes_total)}
      </span>
    </li>
  );
}

/**
 * The accept/reject prompt for incoming files.
 *
 * A sender that picks several files at once produces one offer per file, so a
 * prompt per offer asks the same question N times and blocks the queue behind
 * each answer. Everything pending from one batch is answered together.
 *
 * It used to live inside the transfers page, so an offer only prompted while
 * that page was mounted: a file sent to someone sitting elsewhere arrived,
 * waited and expired. The prompt belongs to the connection, not the page.
 */
export function IncomingOfferDialog() {
  const { t } = useI18n();
  const { incoming, pending, first, totalBytes, many, respond } = useIncomingOfferPrompt();

  return (
    <Dialog
      open={incoming().length > 0}
      // Only the two buttons answer this: the sender stays blocked until the
      // offer is accepted or rejected, so nothing else may close it.
      dismissible={false}
      onOpenChange={() => undefined}
      title={t("transfers.offerTitle")}
      description={
        first()
          ? many()
            ? t("transfers.offerBodyMany", {
                name: first().device_name,
                count: incoming().length,
                size: formatBytes(totalBytes()),
              })
            : t("transfers.offerBody", {
                name: first().device_name,
                file: first().file_name,
                size: formatBytes(first().bytes_total),
              })
          : undefined
      }
      width="sm"
      footer={
        <>
          <Button
            variant="outline"
            disabled={pending()}
            onClick={() => void respond(false)}
            icon={<X size={14} />}
          >
            {t("transfers.reject")}
          </Button>
          <Button
            disabled={pending()}
            onClick={() => void respond(true)}
            icon={<Check size={14} />}
          >
            {t("transfers.accept")}
          </Button>
        </>
      }
    >
      <Show when={many()}>
        <ul class="flex max-h-56 flex-col gap-1 overflow-y-auto">
          <For each={incoming()}>{(offer) => offerRow(offer)}</For>
        </ul>
      </Show>
      <p class="text-label text-muted-foreground">{t("transfers.offerNote")}</p>
    </Dialog>
  );
}
