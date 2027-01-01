import { For, Show } from "solid-js";
import type { ClipboardManualMark } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { PeerAvatar } from "../PeerAvatar";
import { platformLabel } from "../../lib/platform";
import { Section } from "../Section";
import { Clipboard, LoaderCircle, LockKeyhole, Send } from "../../lib/icons";
import { Button } from "../../ui";

/**
 * "Send what is on the clipboard to that device."
 *
 * One target per online trusted device, as a button: sharing the clipboard is
 * an act with a recipient, and picking the recipient is the whole gesture.
 */
export function ClipboardSend(props: {
  pending: string | null;
  markingCurrent: boolean;
  onSend: (deviceId: string) => void;
  onMarkCurrent: (mark: ClipboardManualMark) => void;
}) {
  const engine = useEngine();
  const { t } = useI18n();
  const online = () => (engine.snapshot()?.peers ?? []).filter((p) => p.trusted && p.online);

  return (
    <Section
      id="clipboard-send"
      title={t("clipboard.sendTitle")}
      description={t("clipboard.sendBody")}
      aside={
        <span class="flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-micro text-muted-foreground">
          <LockKeyhole size={11} aria-hidden="true" />
          {t("app.lanOnly")}
        </span>
      }
    >
      <div class="p-3">
        <Show
          when={online().length > 0}
          fallback={
            <p class="flex items-center gap-2 text-label text-muted-foreground">
              <Clipboard size={15} aria-hidden="true" />
              {t("clipboard.noOnlineBody")}
            </p>
          }
        >
          <div class="flex flex-wrap gap-2">
            <For each={online()}>
              {(peer) => (
                <button
                  type="button"
                  class="flex min-w-52 flex-1 items-center gap-2 rounded-lg border border-border px-2.5 py-2 text-left transition-colors hover:border-primary/40 hover:bg-muted/60 disabled:opacity-50"
                  disabled={props.pending !== null}
                  onClick={() => props.onSend(peer.device_id)}
                >
                  <PeerAvatar size="sm" name={peer.name} platform={peer.platform} online />
                  <span class="flex min-w-0 flex-1 flex-col">
                    <span class="truncate text-body-sm font-medium">{peer.name}</span>
                    <span class="truncate text-micro text-muted-foreground">
                      {platformLabel(peer.platform)}
                    </span>
                  </span>
                  <span class="shrink-0 text-muted-foreground" aria-hidden="true">
                    {props.pending === peer.device_id ? (
                      <LoaderCircle size={14} class="animate-spin" />
                    ) : (
                      <Send size={14} />
                    )}
                  </span>
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={engine.snapshot()?.settings.clipboard_detect_sensitive ?? true}>
          <div class="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1.5 rounded-lg border border-border bg-muted/40 px-2.5 py-2">
            <p class="min-w-56 flex-1 text-micro text-muted-foreground">
              {t("clipboard.markCurrentHint")}
            </p>
            <div class="flex flex-wrap gap-1.5">
              <Button
                size="xs"
                variant="outline"
                disabled={props.markingCurrent}
                onClick={() => props.onMarkCurrent("sensitive")}
              >
                {t("clipboard.markCurrentSensitive")}
              </Button>
              <Button
                size="xs"
                variant="ghost"
                disabled={props.markingCurrent}
                onClick={() => props.onMarkCurrent("not_sensitive")}
              >
                {t("clipboard.markCurrentNotSensitive")}
              </Button>
            </div>
          </div>
        </Show>
        <p class="mt-2 text-micro text-muted-foreground">{t("clipboard.readHint")}</p>
      </div>
    </Section>
  );
}
