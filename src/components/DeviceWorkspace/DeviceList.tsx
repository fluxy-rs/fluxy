import { For, Show, createMemo, createSignal } from "solid-js";
import { useHref } from "@solidjs/router";
import type { PeerSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { orderDevices } from "../../lib/device-order";
import { platformLabel } from "../../lib/platform";
import { PeerAvatar } from "../PeerAvatar";
import { PaneHeader } from "../Workspace";
import { Plus, Search, ShieldCheck, Wifi } from "../../lib/icons";

/**
 * Who is here.
 *
 * One list, ordered by the three questions it answers: devices you already
 * talk to and can reach now, devices discovery can see but you have not paired
 * with, and devices you trust that are not on the network. The previous build
 * split those across two pages, so a paired device that was simply switched off
 * was invisible while a stranger's laptop had a row.
 */
export function DeviceList(props: {
  selectedId?: string;
  onSelect: (deviceId: string) => void;
  onAdd: () => void;
}) {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const [filter, setFilter] = createSignal("");

  const peers = createMemo<PeerSummary[]>(() => engine.snapshot()?.peers ?? []);

  const lastMessageAt = (deviceId: string) =>
    engine.chatConversations().find((conversation) => conversation.device_id === deviceId)
      ?.last_at_ms ?? 0;

  const ordered = createMemo(() =>
    orderDevices(peers(), lastMessageAt, locale()).filter((peer) => {
      const needle = filter().trim().toLowerCase();
      if (!needle) return true;
      return (
        peer.name.toLowerCase().includes(needle) ||
        peer.platform.toLowerCase().includes(needle) ||
        (peer.model ?? "").toLowerCase().includes(needle)
      );
    }),
  );

  const trusted = () => ordered().filter((peer) => peer.trusted);
  const nearby = () => ordered().filter((peer) => !peer.trusted);
  const online = () => trusted().filter((peer) => peer.online).length;

  return (
    <>
      <PaneHeader
        title={t("nav.devices")}
        count={trusted().length}
        subtitle={t("devices.paneSubtitle", { online: online(), total: trusted().length })}
        aside={
          <>
            <Show when={nearby().length > 0}>
              <span
                class="rounded-full bg-accent px-1.5 py-0.5 text-micro font-medium text-accent-foreground"
                title={t("devices.nearbyHint")}
              >
                +{nearby().length}
              </span>
            </Show>
            <button
              type="button"
              class="grid size-7 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
              aria-label={t("devices.addAction")}
              title={t("devices.addAction")}
              onClick={() => props.onAdd()}
            >
              <Plus size={16} aria-hidden="true" />
            </button>
          </>
        }
      />

      <div class="flex shrink-0 items-center gap-2 border-b border-border px-3 py-2">
        <Search size={14} class="shrink-0 text-muted-foreground" aria-hidden="true" />
        <input
          class="min-w-0 flex-1 bg-transparent text-body outline-none placeholder:text-muted-foreground/70"
          value={filter()}
          placeholder={t("devices.filterPlaceholder")}
          aria-label={t("devices.filterPlaceholder")}
          onInput={(event) => setFilter(event.currentTarget.value)}
        />
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto">
        <Show
          when={trusted().length > 0}
          fallback={
            <div class="flex flex-col items-center gap-1 px-3 py-6 text-center">
              <ShieldCheck size={20} class="text-muted-foreground" aria-hidden="true" />
              <p class="text-body-sm font-medium">{t("devices.noTrusted")}</p>
              <p class="text-meta text-muted-foreground">{t("devices.noTrustedBody")}</p>
            </div>
          }
        >
          <For each={trusted()}>
            {(peer) => (
              <PeerRow
                peer={peer}
                selected={peer.device_id === props.selectedId}
                onSelect={props.onSelect}
              />
            )}
          </For>
        </Show>

        <Show when={nearby().length > 0}>
          <div class="sticky top-0 z-10 flex items-center gap-1.5 bg-card/95 px-3 py-1.5 text-micro font-medium tracking-wide text-muted-foreground uppercase backdrop-blur">
            <Wifi size={12} aria-hidden="true" />
            {t("devices.nearbyHeading")}
          </div>
          <For each={nearby()}>
            {(peer) => (
              <PeerRow
                peer={peer}
                selected={peer.device_id === props.selectedId}
                onSelect={props.onSelect}
              />
            )}
          </For>
        </Show>

        <Show when={filter().trim() && ordered().length === 0}>
          <p class="px-3 py-6 text-center text-body-sm text-muted-foreground">
            {t("devices.filterEmpty", { query: filter().trim() })}
          </p>
        </Show>
      </div>
    </>
  );
}

/** One device. The second line is whichever of a message or a file came last. */
function PeerRow(props: { peer: PeerSummary; selected: boolean; onSelect: (id: string) => void }) {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const href = useHref(() => `/devices/${encodeURIComponent(props.peer.device_id)}`);

  const preview = createMemo(() => {
    const text = engine
      .chatConversations()
      .find((conversation) => conversation.device_id === props.peer.device_id);
    const file = engine
      .transfers()
      .filter((transfer) => transfer.device_id === props.peer.device_id)
      .sort((a, b) => b.created_at_ms - a.created_at_ms)[0];
    const textAt = text?.last_at_ms ?? 0;
    if (file && file.created_at_ms > textAt) {
      return {
        label: t("chat.lastFile", { name: file.file_name }),
        at: file.created_at_ms,
        file: true,
      };
    }
    return { label: text?.last_message ?? null, at: textAt, file: false };
  });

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
              { "font-mono text-meta": preview().file },
            ]}
          >
            {preview().label ?? detail()}
          </span>
        </span>
      </a>
      <span class="flex shrink-0 flex-col items-end gap-1">
        <Show when={preview().at > 0}>
          <time class="font-mono text-micro text-muted-foreground">
            {new Date(preview().at).toLocaleDateString(locale(), {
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
