import type { ChatMessageView, TransferAction, TransferSummary } from "../../bindings";
import type { TextMenuAction, TimelineEntry } from "./ChatWorkspace.types";

/** What a conversation's scroller needs from its owner. */
export type TimelineProps = {
  deviceId: string | undefined;
  entries: TimelineEntry[];
  busyTransferId: string | null;
  retryingMessageId: string | null;
  selectableMessageId: string | null;
  peerName: string;
  peerOnline: boolean;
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
};
