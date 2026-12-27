import { For, Show } from "solid-js";

import { useI18n } from "../../i18n";
import { Plus, Search, ShieldCheck, Wifi } from "../../lib/icons";
import { PaneHeader } from "../Workspace";
import { NetworkSwitcher } from "../NetworkSwitcher";
import { EMPTY_PREVIEW, PeerRow } from "./PeerRow";
import { useDeviceList } from "./useDeviceList";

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
  const { t } = useI18n();
  const list = useDeviceList();

  return (
    <>
      <PaneHeader
        title={t("nav.devices")}
        count={list.trustedTotal()}
        subtitle={t("devices.paneSubtitle", {
          online: list.onlineTotal(),
          total: list.trustedTotal(),
        })}
        aside={
          <>
            <Show when={list.nearbyTotal() > 0}>
              <span
                class="rounded-full bg-accent px-1.5 py-0.5 text-micro font-medium text-accent-foreground"
                title={t("devices.nearbyHint")}
              >
                +{list.nearbyTotal()}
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
          value={list.filter()}
          placeholder={t("devices.filterPlaceholder")}
          aria-label={t("devices.filterPlaceholder")}
          onInput={(event) => list.setFilter(event.currentTarget.value)}
        />
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto">
        <Show
          when={list.trusted().length > 0}
          fallback={
            <Show when={!list.filter().trim()}>
              <div class="flex flex-col items-center gap-1 px-3 py-6 text-center">
                <ShieldCheck size={20} class="text-muted-foreground" aria-hidden="true" />
                <p class="text-body-sm font-medium">{t("devices.noTrusted")}</p>
                <p class="text-meta text-muted-foreground">{t("devices.noTrustedBody")}</p>
              </div>
            </Show>
          }
        >
          <For each={list.trusted()}>
            {(peer) => (
              <PeerRow
                peer={peer}
                preview={list.previews().get(peer.device_id) ?? EMPTY_PREVIEW}
                selected={peer.device_id === props.selectedId}
                onSelect={props.onSelect}
              />
            )}
          </For>
        </Show>

        <Show when={list.nearby().length > 0}>
          <div class="sticky top-0 z-10 flex items-center gap-1.5 bg-card/95 px-3 py-1.5 text-micro font-medium tracking-wide text-muted-foreground uppercase backdrop-blur">
            <Wifi size={12} aria-hidden="true" />
            {t("devices.nearbyHeading")}
          </div>
          <For each={list.nearby()}>
            {(peer) => (
              <PeerRow
                peer={peer}
                preview={list.previews().get(peer.device_id) ?? EMPTY_PREVIEW}
                selected={peer.device_id === props.selectedId}
                onSelect={props.onSelect}
              />
            )}
          </For>
        </Show>

        <Show when={list.filter().trim() && list.ordered().length === 0}>
          <p class="px-3 py-6 text-center text-body-sm text-muted-foreground">
            {t("devices.filterEmpty", { query: list.filter().trim() })}
          </p>
        </Show>
      </div>

      <NetworkSwitcher />
    </>
  );
}
