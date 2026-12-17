import { Show } from "solid-js";
import type { PeerSummary } from "../../bindings";
import { useI18n } from "../../i18n";
import { platformLabel } from "../../lib/platform";
import { PeerAvatar } from "../PeerAvatar";
import { Button } from "../../ui";
import { ChevronLeft, Info, ShieldCheck } from "../../lib/icons";

/**
 * Who you are talking to.
 *
 * One header, and no tabs under it: a conversation is the subject of this pane,
 * and text, files and clipboard notes are all messages inside it. The previous
 * build asked you to choose between "conversation" and "files" first, which is
 * a question a transfer tool asks. A messenger puts everything that was said in
 * one stream and keeps the facts about the device one click away, which is what
 * the info button is for.
 */
export function DeviceHeader(props: {
  peer: PeerSummary;
  onBack?: () => void;
  onDetails: () => void;
  onPair: () => void;
  pairingBusy: boolean;
  /** Transfers for this device alone; the section-wide count is not its business. */
  active: number;
  /** The most recent thing said, a message or a file, when nothing else fits. */
  lastSeen?: string | null;
}) {
  const { t } = useI18n();

  const subtitle = () => {
    const hardware = [props.peer.manufacturer, props.peer.model].filter(Boolean).join(" ");
    return hardware || platformLabel(props.peer.platform);
  };

  return (
    <header class="flex shrink-0 items-center gap-2.5 border-b border-border px-3 py-2.5">
      <Show when={props.onBack}>
        <button
          type="button"
          class="-ml-1 grid size-9 shrink-0 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground lg:hidden"
          aria-label={t("devices.backToList")}
          onClick={() => props.onBack?.()}
        >
          <ChevronLeft size={19} aria-hidden="true" />
        </button>
      </Show>

      <PeerAvatar
        name={props.peer.name}
        platform={props.peer.platform}
        online={props.peer.online}
      />

      <div class="flex min-w-0 flex-1 flex-col">
        <div class="flex min-w-0 items-baseline gap-2">
          <h2 class="truncate text-heading font-semibold tracking-[-0.01em]">{props.peer.name}</h2>
          <span class="hidden shrink-0 truncate text-meta text-muted-foreground sm:inline">
            {subtitle()}
          </span>
        </div>
        <p class="flex items-center gap-1.5 truncate text-meta text-muted-foreground">
          <Show
            when={props.peer.online}
            fallback={
              <span
                class="size-1.5 shrink-0 rounded-full bg-muted-foreground/40"
                aria-hidden="true"
              />
            }
          >
            <span class="size-1.5 shrink-0 rounded-full bg-(--flow-a)" aria-hidden="true" />
          </Show>
          <span>{props.peer.online ? t("devices.online") : t("devices.offline")}</span>
          <Show when={props.active > 0}>
            <span aria-hidden="true">·</span>
            <span>{t("transfers.runningNow", { count: props.active })}</span>
          </Show>
          <Show when={!props.peer.trusted}>
            <span aria-hidden="true">·</span>
            <span>{t("devices.unpaired")}</span>
          </Show>
          <Show when={props.peer.trusted && !props.peer.online && props.lastSeen}>
            <span aria-hidden="true">·</span>
            <span class="truncate">{props.lastSeen}</span>
          </Show>
        </p>
      </div>

      <Show
        when={props.peer.trusted}
        fallback={
          <Button
            size="sm"
            variant="primary"
            disabled={props.pairingBusy}
            onClick={() => props.onPair()}
            icon={<ShieldCheck size={14} />}
          >
            {t("devices.pairAction")}
          </Button>
        }
      >
        <button
          type="button"
          class="grid size-9 shrink-0 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          aria-label={t("devices.detailsOpen")}
          title={t("devices.detailsOpen")}
          onClick={() => props.onDetails()}
        >
          <Info size={18} aria-hidden="true" />
        </button>
      </Show>
    </header>
  );
}
