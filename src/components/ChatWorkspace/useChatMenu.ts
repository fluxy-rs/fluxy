import { createSignal } from "solid-js";
import {
  Copy,
  Info,
  Share2,
  TextCursorInput as TextSelect,
  Trash as Trash2,
} from "../../lib/icons";
import type { ChatMessageView, TransferSummary } from "../../bindings";
import type { useI18n } from "../../i18n";
import type { MessageAction } from "../MessageActions";
import { menuAnchorFrom } from "./ChatWorkspace.utils";
import type { MenuAnchor, MenuTarget, TextMenuAction } from "./ChatWorkspace.types";

type Translator = ReturnType<typeof useI18n>["t"];

/**
 * The message actions: one panel and two targets, plus the desktop text menu.
 *
 * A file card offers details, forward and delete; a text bubble offers copy,
 * forward, select-text and delete. Touch opens the floating panel; a desktop
 * right-click runs the same text handlers through `onTextAction`.
 */
export function createChatMenu(input: {
  t: Translator;
  hiddenMessages: () => readonly string[];
  onHideMessage: (messageId: string) => void;
  onDetails: (transfer: TransferSummary) => void;
  onDeleteFile: (transfer: TransferSummary) => void;
  onForwardFile: (transfer: TransferSummary) => void;
  onForwardText: (text: string) => void;
  onCopy: (message: ChatMessageView) => void;
  onSelectText: (message: ChatMessageView) => void;
  onClearSelection: () => void;
}) {
  const [target, setTarget] = createSignal<MenuTarget | null>(null);
  const [anchor, setAnchor] = createSignal<MenuAnchor | null>(null);

  /// The point the menu hangs from: the horizontal centre and the top edge of
  /// the message, so the panel opens above it rather than across it.
  const anchorOf = (event: MouseEvent): MenuAnchor => {
    // `currentTarget` is cleared once dispatch ends, and the timer fires later.
    return menuAnchorFrom(event.target as HTMLElement | null, {
      x: event.clientX,
      y: event.clientY,
    });
  };

  const actions = (): MessageAction[] => {
    const current = target();
    if (!current) return [];
    const forward = (onSelect: () => void): MessageAction => ({
      label: input.t("chat.forward"),
      icon: Share2,
      onSelect,
    });
    const remove = (onSelect: () => void): MessageAction => ({
      label: input.t("chat.delete"),
      icon: Trash2,
      destructive: true,
      onSelect,
    });

    if (current.kind === "file") {
      return [
        {
          label: input.t("chat.details"),
          icon: Info,
          onSelect: () => input.onDetails(current.transfer),
        },
        forward(() => input.onForwardFile(current.transfer)),
        remove(() => input.onDeleteFile(current.transfer)),
      ];
    }
    return [
      {
        label: input.t("chat.copy"),
        icon: Copy,
        onSelect: () => onTextAction("copy", current.message),
      },
      forward(() => onTextAction("forward", current.message)),
      {
        label: input.t("chat.selectText"),
        icon: TextSelect,
        onSelect: () => onTextAction("select", current.message),
      },
      remove(() => onTextAction("hide", current.message)),
    ];
  };

  const onFileLongPress = (event: PointerEvent, transfer: TransferSummary) => {
    setAnchor(anchorOf(event));
    setTarget({ kind: "file", transfer });
  };

  /// The text actions shared by the long-press panel and the desktop context
  /// menu, so the two entrances cannot drift apart.
  const onTextAction = (action: TextMenuAction, message: ChatMessageView) => {
    switch (action) {
      case "copy":
        input.onCopy(message);
        break;
      case "forward":
        input.onForwardText(message.text);
        break;
      case "select":
        input.onClearSelection();
        input.onSelectText(message);
        break;
      case "hide":
        input.onHideMessage(message.message_id);
        break;
    }
  };

  /// One entrance for both gestures: a long press on a touch screen and a right
  /// click with a mouse open the same panel over the same message.
  const onTextLongPress = (event: MouseEvent, message: ChatMessageView) => {
    // A new menu means a new target: the previous message gives its selection back.
    input.onClearSelection();
    setAnchor(anchorOf(event));
    setTarget({ kind: "text", message });
  };

  return {
    target,
    setTarget,
    anchor,
    setAnchor,
    actions,
    onFileLongPress,
    onTextLongPress,
    onTextAction,
  };
}
