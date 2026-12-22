import { Show } from "solid-js";
import { useHref } from "@solidjs/router";
import type { PeerSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { platformLabel } from "../../lib/platform";
import { PeerAvatar } from "../PeerAvatar";

/** The second line of a row: whichever of a message or a file came last. */
export type PeerPreview = { label: string | null; at: number; file: boolean };

/** A device row with no history yet. */
export const EMPTY_PREVIEW: PeerPreview = { label: null, at: 0, file: false };

/** One device. The second line is whichever of a message or a file came last. */
export function PeerRow(props: {
  peer: PeerSummary;
  preview: PeerPreview;
  selected: boolean;
  onSelect: (id: string) => void;
}) {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const href = useHref(() => `/devices/${encodeURIComponent(props.peer.device_id)}`);

  const detail = () =>
    props.peer.trusted
      ? props.peer.model || platformLabel(props.peer.platform)
      : t("devices.discoveredOn", { platform: platformLabel(props.peer.platform) });

  return (
    // The row is not one big link any more. The pair button used to be a span
    // with role="button" nested inside the anchor - focusable content inside
    // interactive content, which is invalid and left the pairing action
    // unreachable by keyboard. Now the link is the left side and the action is
    // its sibling, both real elements.
    <div
      class={[
        "relative flex w-full items-center gap-2.5 px-3 py-2.5 transition-colors",
        props.selected ? "bg-accent/60" : "hover:bg-muted/60",
      ]}
    >
      <Show when={props.selected}>
        <span class="absolute inset-y-1 left-0 w-0.75 rounded-full flow-rule" aria-hidden="true" />
      </Show>
      <a
        href={href()}
        class="flex min-w-0 flex-1 items-center gap-2.5 text-left"
        aria-current={props.selected ? "page" : undefined}
        onClick={(event) => {
          // A modified or middle click still opens a real link; a plain click is
          // the selection, so the detail pane keeps its state.
          if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return;
          event.preventDefault();
          props.onSelect(props.peer.device_id);
        }}
      >
        <PeerAvatar
          name={props.peer.name}
          platform={props.peer.platform}
          online={props.peer.trusted && props.peer.online}
        />
        <span class="flex min-w-0 flex-1 flex-col">
          <span class="flex min-w-0 items-center gap-1.5">
            <span class="truncate text-body font-medium">{props.peer.name}</span>
            <Show when={!props.peer.trusted}>
              <span class="shrink-0 rounded bg-muted px-1 py-px text-micro text-muted-foreground">
                {t("devices.unpaired")}
              </span>
            </Show>
          </span>
          <span
            class={[
              "truncate text-label text-muted-foreground",
              { "font-mono text-meta": props.preview.file },
            ]}
          >
            {props.preview.label ?? detail()}
          </span>
        </span>
      </a>
      <span class="flex shrink-0 flex-col items-end gap-1">
        <Show when={props.preview.at > 0}>
          <time class="font-mono text-micro text-muted-foreground">
            {new Date(props.preview.at).toLocaleDateString(locale(), {
              month: "short",
              day: "numeric",
            })}
          </time>
        </Show>
        <Show when={!props.peer.trusted}>
          <button
            type="button"
            class="rounded text-micro font-medium text-primary transition-colors hover:underline"
            aria-label={t("pairing.pairWith", { name: props.peer.name })}
            onClick={() => void engine.pairStart(props.peer.device_id)}
          >
            {t("devices.pairAction")}
          </button>
        </Show>
        <Show when={props.peer.trusted && props.peer.online}>
          <span
            class="size-1.5 rounded-full bg-(--flow-a)"
            role="img"
            aria-label={t("devices.online")}
          />
        </Show>
      </span>
    </div>
  );
}
