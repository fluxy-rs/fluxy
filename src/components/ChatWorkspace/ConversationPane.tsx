import { Show } from "solid-js";
import type { PeerSummary, TransferSummary } from "../../bindings";
import { useI18n } from "../../i18n";
import { MessageActions } from "../MessageActions";
import { NetworkSwitcher } from "../NetworkSwitcher";
import { ChatComposer } from "./ChatComposer";
import { ChatWorkspaceDialogs } from "./ChatWorkspaceDialogs";
import { ChatTimeline } from "./ChatTimeline";
import { useChatWorkspace } from "./useChatWorkspace";
import { WifiOff } from "../../lib/icons";

/**
 * The conversation: everything that has been said, and the place to say more.
 *
 * Text and files share one stream because they are one exchange. A file is
 * sized, has a state and can be opened; a sentence is none of those - but both
 * arrived in the same conversation and both are read in order, which is what a
 * messenger is for.
 */
export function ConversationPane(props: {
  peer: PeerSummary;
  onAttach: () => void;
  onSendClipboard: () => void;
}) {
  const { t } = useI18n();
  const workspace = useChatWorkspace({ peer: props.peer });

  return (
    <div
      class="relative flex min-h-0 flex-1 flex-col"
      onPointerDown={(event: PointerEvent) => {
        const id = workspace.selection.selectable();
        if (!id) return;
        const target = event.target as HTMLElement | null;
        if (!target?.closest(`[data-message-id="${id}"]`)) {
          workspace.selection.setSelectable(null);
        }
      }}
    >
      {/*
        The strip explains the history, so it only appears when there is some.
        With an empty thread the empty state carries the same news, and saying
        it twice on one screen reads as an error message.
      */}
      <Show when={!props.peer.online && workspace.timeline().length > 0}>
        <p class="flex shrink-0 items-center justify-center gap-1.5 border-b border-border bg-muted/60 px-3 py-1.5 text-label text-muted-foreground">
          <WifiOff size={13} aria-hidden="true" />
          {t("chat.offlineHint")}
        </p>
      </Show>

      <ChatTimeline
        deviceId={props.peer.device_id}
        entries={workspace.timeline()}
        busyTransferId={workspace.engine.transferBusy()}
        retryingMessageId={workspace.actions.retrying()}
        selectableMessageId={workspace.selection.selectable()}
        peerName={props.peer.name}
        peerOnline={props.peer.online}
        desktopMenuDisabled={!workspace.engine.desktop || workspace.engine.mobile()}
        canForward={(transfer: TransferSummary) => workspace.forwardTargets(transfer).length > 0}
        onOpenFile={(transfer) => void workspace.actions.openReceived(transfer)}
        onRevealFile={(transfer) => void workspace.actions.revealFile(transfer)}
        onDeleteFile={(transfer) => workspace.dialogs.setRemove(transfer)}
        onDetailsFile={(transfer) => workspace.dialogs.setDetails(transfer)}
        onForwardFile={(transfer) => workspace.dialogs.setForwardFile(transfer)}
        onFileLongPress={(event, transfer) => workspace.menu.onFileLongPress(event, transfer)}
        onTextLongPress={(event, message) => workspace.menu.onTextLongPress(event, message)}
        onTextAction={workspace.menu.onTextAction}
        onControl={(transfer, action) => workspace.onControl(transfer, action)}
        onRetry={(message) => void workspace.actions.retry(message)}
      />

      {/*
        An offline device gets no composer. Text cannot be sent, and neither can
        a file: the runtime answers `peer_offline` for a device it has no
        session with, so every control in this row would be a button that only
        produces an error toast.
      */}
      <Show when={props.peer.online}>
        <ChatComposer
          draft={workspace.actions.draft()}
          sending={workspace.actions.sending()}
          canSend={workspace.actions.canSend()}
          onDraft={workspace.actions.setDraft}
          onSend={() => void workspace.actions.send()}
          onAttach={() => void workspace.actions.attach()}
          onClipboard={props.onSendClipboard}
        />
      </Show>

      <MessageActions
        open={workspace.menu.target() !== null}
        anchor={workspace.menu.anchor()}
        onClose={() => workspace.menu.setTarget(null)}
        actions={workspace.menu.actions()}
        label={t("chat.actions")}
      />

      <ChatWorkspaceDialogs workspace={workspace} />

      {/* On a compact screen the device list (and its footer) is off-screen, so
          the conversation carries the same trigger at its bottom. */}
      <div class="shrink-0 lg:hidden" data-slot="conversation-network">
        <NetworkSwitcher />
      </div>
    </div>
  );
}
