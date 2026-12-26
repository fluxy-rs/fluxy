import { Show, createMemo, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import type { PeerSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { DeviceHeader } from "./DeviceHeader";
import { DeviceDetailsPane } from "./DeviceDetailsPane";
import { ConversationPane } from "../ChatWorkspace";
import { EmptyPane } from "../EmptyPane";
import { Button, Dialog } from "../../ui";
import { Plus, ShieldCheck, Users } from "../../lib/icons";
import { formatClock } from "../../lib/format";

/**
 * One device, and the conversation with it.
 *
 * A conversation is the whole subject here. Text, a file, a folder, a clipboard
 * note - they are all things one of you said, and they share one timeline,
 * because a messenger that separates "messages" from "files" makes you
 * reassemble an exchange on your own.
 *
 * The facts about the device - its id, its address, its clipboard policy, how
 * to forget it - are one button away in a sheet. They are reference, not
 * conversation, so they must not take a permanent column or a tab of their own.
 */
export function DeviceWorkspace(props: {
  peer: PeerSummary | undefined;
  onBack: () => void;
  onAdd: () => void;
  onAttach: (deviceId: string) => void;
  onSendClipboard: (deviceId: string) => void;
}) {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const navigate = useNavigate();
  const [detailsOpen, setDetailsOpen] = createSignal(false);

  const pairingBusy = () => engine.pairingBusy() || Boolean(engine.pairing());

  /**
   * What was last exchanged with this peer, for the "offline since" line.
   * Messages and files are both answers to that question.
   */
  const lastSeen = createMemo(() => {
    const peer = props.peer;
    if (!peer) return null;
    const message = engine
      .chatMessages()
      .filter((item) => item.device_id === peer.device_id)
      .sort((a, b) => b.created_at_ms - a.created_at_ms)[0];
    const file = engine
      .transfers()
      .filter((item) => item.device_id === peer.device_id)
      .sort((a, b) => b.created_at_ms - a.created_at_ms)[0];
    const at = Math.max(message?.created_at_ms ?? 0, file?.created_at_ms ?? 0);
    return at > 0 ? t("devices.lastSeenAt", { time: formatClock(at, locale()) }) : null;
  });

  return (
    <Show when={props.peer} fallback={<NoDevice onAdd={() => props.onAdd()} />}>
      {(current) => (
        <>
          <DeviceHeader
            peer={current()}
            onBack={props.onBack}
            onDetails={() => setDetailsOpen(true)}
            pairingBusy={pairingBusy()}
            active={
              engine
                .transfers()
                .filter(
                  (transfer) =>
                    transfer.device_id === current().device_id &&
                    (transfer.state === "transferring" ||
                      transfer.state === "preparing" ||
                      transfer.state === "queued"),
                ).length
            }
            lastSeen={lastSeen()}
            onPair={() => void engine.pairStart(current().device_id)}
          />

          <Show
            when={current().trusted}
            fallback={
              <EmptyPane
                icon={<ShieldCheck size={20} aria-hidden="true" />}
                title={t("devices.unpairedTitle")}
                body={t("devices.unpairedBody")}
                action={
                  <Button
                    size="sm"
                    disabled={pairingBusy()}
                    onClick={() => void engine.pairStart(current().device_id)}
                    icon={<ShieldCheck size={14} />}
                  >
                    {t("devices.pairAction")}
                  </Button>
                }
              />
            }
          >
            {/*
              The peer is read inside this tracked branch and passed as a
              value. Handing the accessor down - `peer={current}` - makes the
              child read a signal outside its own tracking scope, which Solid 2
              reports as STRICT_READ_UNTRACKED and a conversation that never
              updates when the selection changes.
            */}
            {(() => {
              const peer = current();
              return (
                <ConversationPane
                  peer={peer}
                  onAttach={() => props.onAttach(peer.device_id)}
                  onSendClipboard={() => props.onSendClipboard(peer.device_id)}
                />
              );
            })()}
          </Show>

          <Dialog
            open={detailsOpen()}
            onOpenChange={setDetailsOpen}
            title={t("devices.detailsOpen")}
            description={t("devices.detailsBody")}
            width="md"
          >
            <DeviceDetailsPane
              peer={current()}
              onRemoved={() => {
                setDetailsOpen(false);
                navigate("/devices");
              }}
            />
          </Dialog>
        </>
      )}
    </Show>
  );
}

/** Nothing selected: say where the list is, and offer the way to add one. */
function NoDevice(props: { onAdd: () => void }) {
  const { t } = useI18n();
  return (
    <EmptyPane
      icon={<Users size={20} aria-hidden="true" />}
      title={t("devices.selectTitle")}
      body={t("devices.selectBody")}
      action={
        <Button
          size="sm"
          variant="outline"
          icon={<Plus size={14} aria-hidden="true" />}
          onClick={() => props.onAdd()}
        >
          {t("devices.addAction")}
        </Button>
      }
    />
  );
}
