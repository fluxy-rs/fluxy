import { Show } from "solid-js";
import type { ChatMessageView, TransferAction, TransferSummary } from "../../bindings";
import { FileCard } from "./FileCard";
import { TextBubble } from "./TextBubble";
import type { TextMenuAction, TimelineEntry } from "./ChatWorkspace.types";

/**
 * One row of a conversation: a sentence or a file.
 *
 * They are rendered by the same component because they are the same thing in
 * the same stream; what differs is only how much chrome the thing needs. A file
 * carries state - queued, moving, failed, done - and a sentence carries a
 * delivery status, but both are read top to bottom in the order they happened.
 */
export function TimelineRow(props: {
  entry: TimelineEntry;
  peerName: string;
  peerOnline: boolean;
  busy: boolean;
  retrying: boolean;
  selectable: boolean;
  desktopMenuDisabled: boolean;
  canForward: (transfer: TransferSummary) => boolean;
  onOpenFile: (transfer: TransferSummary) => void;
  onRevealFile: (transfer: TransferSummary) => void;
  onDeleteFile: (transfer: TransferSummary) => void;
  onDetailsFile: (transfer: TransferSummary) => void;
  onForwardFile: (transfer: TransferSummary) => void;
  onFileLongPress: (event: PointerEvent, transfer: TransferSummary) => void;
  onTextLongPress: (event: MouseEvent, message: ChatMessageView) => void;
  onTextAction: (action: TextMenuAction, message: ChatMessageView) => void;
  onControl: (transfer: TransferSummary, action: TransferAction) => void;
  onRetry: (message: ChatMessageView) => void;
}) {
  return (
    <Show
      when={props.entry.kind === "file" ? props.entry.transfer : undefined}
      fallback={
        <Show when={props.entry.kind === "text" ? props.entry.message : undefined}>
          {(message) => (
            <TextBubble
              message={message()}
              peerName={props.peerName}
              peerOnline={props.peerOnline}
              retrying={props.retrying}
              selectable={props.selectable}
              desktopMenuDisabled={props.desktopMenuDisabled}
              onLongPress={(event) => props.onTextLongPress(event, message())}
              onMenu={(event) => props.onTextLongPress(event, message())}
              onAction={(action) => props.onTextAction(action, message())}
              onRetry={() => props.onRetry(message())}
            />
          )}
        </Show>
      }
    >
      {(transfer) => (
        <FileCard
          transfer={transfer()}
          busy={props.busy}
          canForward={props.canForward(transfer())}
          desktopMenuDisabled={props.desktopMenuDisabled}
          onOpen={() => props.onOpenFile(transfer())}
          onReveal={() => props.onRevealFile(transfer())}
          onDelete={() => props.onDeleteFile(transfer())}
          onDetails={() => props.onDetailsFile(transfer())}
          onForward={() => props.onForwardFile(transfer())}
          onLongPress={(event) => props.onFileLongPress(event, transfer())}
          onControl={(action) => props.onControl(transfer(), action)}
        />
      )}
    </Show>
  );
}
