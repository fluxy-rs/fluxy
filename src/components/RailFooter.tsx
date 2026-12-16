import { Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { useTransferSummary } from "../state/transfers";
import { PairingQrDialog } from "./PairingQrDialog";
import { QrCode } from "../lib/icons";

/**
 * The bottom of the spine: what is moving, and how another device gets in.
 *
 * The progress line is the whole live surface of the app - it is the only place
 * that says "something is transferring" when you are looking at something else
 * - so it is also the way back to the conversation that owns the busiest
 * stream. Below it, the QR code, because adding a device is the one setup step
 * that has to be reachable from anywhere.
 */
export function RailFooter() {
  const engine = useEngine();
  const { t } = useI18n();
  const navigate = useNavigate();
  const queue = useTransferSummary();
  const [qrOpen, setQrOpen] = createSignal(false);

  const status = () => engine.snapshot()?.status;
  const state = () => (engine.loading() ? "loading" : engine.snapshot() ? "ready" : "offline");
  /// Data is actually flowing. A stalled transfer is `active` but not moving.
  const moving = () => queue().moving > 0;
  /// Stopped and needs the user: resume, accept, or dismiss.
  const stalled = () => queue().moving === 0 && queue().active > 0;

  return (
    <>
      <div class="mt-auto flex w-full flex-col items-center gap-2 pt-2 xl:items-stretch">
        <Show when={moving()}>
          <button
            type="button"
            class="flex flex-col gap-1.5 rounded-lg px-0 py-2 transition-colors hover:bg-sidebar-accent/60 xl:px-2.5"
            onClick={() => {
              // A transfer belongs to a conversation, so watching it means
              // opening that conversation, not a queue page.
              const deviceId = queue().focusDeviceId;
              navigate(deviceId ? `/devices/${encodeURIComponent(deviceId)}` : "/devices");
            }}
            title={t("transfers.queueHint", { count: queue().active })}
          >
            <span class="flex items-center justify-center gap-2 text-meta text-(--fx-spine-muted) xl:justify-between">
              <span class="hidden truncate xl:inline">{t("transfers.inFlight")}</span>
              <span class="font-mono">{queue().percent}%</span>
            </span>
            <span class="mx-auto h-0.75 w-8 overflow-hidden rounded-full bg-white/15 xl:mx-0 xl:w-full">
              <span
                class="block h-full rounded-full flow-rule transition-[width] duration-500"
                style={{ width: `${Math.max(4, queue().percent)}%` }}
              />
            </span>
          </button>
        </Show>

        {/*
          A stopped transfer is not "moving", so it has no progress bar - a bar
          that does not advance is a lie about motion. It still needs to be
          reachable, and still needs to say how far it got, which is what this
          row says: where it stands, not that it is running.
        */}
        <Show when={stalled()}>
          <button
            type="button"
            class="flex flex-col gap-1.5 rounded-lg px-0 py-2 transition-colors hover:bg-sidebar-accent/60 xl:px-2.5"
            onClick={() => {
              const deviceId = queue().focusDeviceId;
              navigate(deviceId ? `/devices/${encodeURIComponent(deviceId)}` : "/devices");
            }}
            title={t("transfers.stalledHint", { count: queue().active })}
          >
            <span class="flex items-center justify-center gap-2 text-meta text-(--fx-spine-muted) xl:justify-between">
              <span class="hidden truncate xl:inline">{t("transfers.stalled")}</span>
              <span class="font-mono">{queue().percent}%</span>
            </span>
            <span class="mx-auto h-0.75 w-8 overflow-hidden rounded-full bg-white/15 xl:mx-0 xl:w-full">
              <span
                class="block h-full rounded-full bg-warning transition-[width] duration-500"
                style={{ width: `${Math.max(4, queue().percent)}%` }}
              />
            </span>
          </button>
        </Show>

        <button
          type="button"
          class="flex items-center justify-center gap-3 rounded-lg py-2 text-(--fx-spine-muted) transition-colors hover:bg-sidebar-accent/60 hover:text-sidebar-foreground xl:justify-start xl:px-2.5"
          aria-label={t("pairing.myQrTitle")}
          title={t("pairing.myQrTitle")}
          onClick={() => setQrOpen(true)}
        >
          <span class="grid w-full place-items-center xl:w-5 xl:place-items-start">
            <QrCode size={19} aria-hidden="true" />
          </span>
          <span class="hidden flex-1 truncate text-sm xl:block">{t("pairing.myQrTitle")}</span>
        </button>

        <div
          class="flex items-center justify-center gap-2 rounded-lg py-1.5 xl:justify-start xl:px-2.5"
          title={`${status()?.device_name ?? ""} · ${status()?.listen_port ?? ""}`}
        >
          <span class="grid w-full place-items-center xl:w-5 xl:place-items-start">
            <span
              class={[
                "size-2 rounded-full",
                state() === "ready"
                  ? "bg-(--flow-a)"
                  : state() === "loading"
                    ? "bg-warning"
                    : "bg-destructive",
              ]}
              aria-hidden="true"
            />
          </span>
          <span class="hidden flex-1 truncate text-meta text-(--fx-spine-muted) xl:block">
            {state() === "ready"
              ? t("status.readyWith", { port: status()?.listen_port ?? 0 })
              : state() === "loading"
                ? t("status.connecting")
                : t("status.offline")}
          </span>
        </div>
      </div>

      <Show when={qrOpen()}>
        <PairingQrDialog open={qrOpen()} onOpenChange={setQrOpen} />
      </Show>
    </>
  );
}
