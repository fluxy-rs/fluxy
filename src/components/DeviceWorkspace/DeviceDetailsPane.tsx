import { Show, createSignal } from "solid-js";
import type { PeerSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Button, toast } from "../../ui";
import { Clock3, ShieldOff } from "../../lib/icons";
import { DeviceIdentity } from "./DeviceIdentity";
import { DevicePolicy } from "./DevicePolicy";

/**
 * What this machine knows about a device, and the decisions that belong to it.
 *
 * The device is the subject: what it is, how it treats what arrives from here,
 * how it treats what arrives from anywhere, and how to forget it. Every choice
 * is written to the runtime immediately - there is no save button, because a
 * policy you set is a policy that is in force.
 */
export function DeviceDetailsPane(props: { peer: PeerSummary; onRemoved: () => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const [confirmRemove, setConfirmRemove] = createSignal(false);
  const [busy, setBusy] = createSignal(false);

  const peer = () => props.peer;
  const mine = () =>
    engine.transfers().filter((transfer) => transfer.device_id === peer().device_id);
  const active = () =>
    mine().filter((transfer) => ["transferring", "preparing", "queued"].includes(transfer.state))
      .length;
  const messages = () =>
    engine.chatMessages().filter((message) => message.device_id === peer().device_id).length;

  async function remove() {
    setBusy(true);
    try {
      await engine.removeTrust(peer().device_id);
      toast.success(t("devices.trustRemoved", { name: peer().name }));
      setConfirmRemove(false);
      props.onRemoved();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="flex flex-col gap-4">
      <DeviceIdentity peer={peer()} messages={messages()} files={mine().length} active={active()} />

      <Show
        when={peer().trusted}
        fallback={
          <p class="flex items-start gap-2 rounded-lg bg-muted px-3 py-2 text-body-sm text-muted-foreground">
            <Clock3 size={15} class="mt-0.5 shrink-0" aria-hidden="true" />
            {t("devices.unpairedBody")}
          </p>
        }
      >
        <DevicePolicy peer={peer()} />

        <section class="flex flex-col gap-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2.5">
          <div class="flex items-center justify-between gap-3">
            <div class="min-w-0">
              <p class="text-body font-medium text-destructive">
                {t("devices.removeTrustHeading")}
              </p>
              <p class="text-label text-muted-foreground">{t("devices.removeTrustBody")}</p>
            </div>
            <Button
              variant="ghost"
              size="sm"
              aria-label={t("devices.removeTrustTitle")}
              onClick={() => setConfirmRemove(true)}
              icon={<ShieldOff size={14} />}
            >
              {t("devices.removeTrustAction")}
            </Button>
          </div>
          <Show when={confirmRemove()}>
            <div class="flex items-center justify-between gap-2 border-t border-destructive/20 pt-2">
              <span class="text-label text-destructive">
                {t("devices.removeTrustConfirm", { name: peer().name })}
              </span>
              <div class="flex shrink-0 gap-1">
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => setConfirmRemove(false)}
                  disabled={busy()}
                >
                  {t("common.cancel")}
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  onClick={() => void remove()}
                  disabled={busy()}
                >
                  {t("devices.removeTrustAction")}
                </Button>
              </div>
            </div>
          </Show>
        </section>
      </Show>
    </div>
  );
}
