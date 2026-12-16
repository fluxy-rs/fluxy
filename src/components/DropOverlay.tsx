import { Show } from "solid-js";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { Paperclip } from "../lib/icons";

/**
 * "Drop it on a device."
 *
 * A drop used to be claimed by whatever conversation was open, so dropping a
 * file while the device list was showing did nothing at all - silently, because
 * the engine kept the drop and no thread existed to take it. The window is the
 * target now, and the overlay offers the devices that can take it; picking one
 * opens that device, where the existing drop effect claims the files.
 */
export function DropOverlay(props: { onOpen: (deviceId: string) => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const targets = () =>
    (engine.snapshot()?.peers ?? []).filter((peer) => peer.trusted && peer.online);

  return (
    <Show when={engine.dragActive()}>
      <div class="pointer-events-none fixed inset-0 z-40 grid place-items-center bg-background/70 backdrop-blur-sm">
        <div class="pointer-events-auto flex w-[min(30rem,90vw)] flex-col gap-3 rounded-2xl border-2 border-dashed border-primary/50 bg-card p-5 shadow-xl">
          <div class="flex items-center gap-2">
            <Paperclip size={18} class="text-primary" aria-hidden="true" />
            <p class="text-body font-medium">{t("chat.dropHere")}</p>
          </div>
          <Show
            when={targets().length > 0}
            fallback={<p class="text-label text-muted-foreground">{t("drop.noDevice")}</p>}
          >
            <ul class="flex flex-col gap-1">
              {targets().map((peer) => (
                <li>
                  <button
                    type="button"
                    class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-muted"
                    onClick={() => props.onOpen(peer.device_id)}
                  >
                    <span class="truncate text-body font-medium">{peer.name}</span>
                    <span class="shrink-0 text-label text-muted-foreground">
                      {t("drop.sendTo")}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </Show>
        </div>
      </div>
    </Show>
  );
}
