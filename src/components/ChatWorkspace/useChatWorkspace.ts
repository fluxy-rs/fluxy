import { createMemo, createSignal } from "solid-js";
import type { PeerSummary, TransferSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { toast } from "../../ui";
import type { MenuTarget, TimelineEntry } from "./ChatWorkspace.types";
import * as commands from "./ChatWorkspace.commands";
import { buildTimeline } from "./ChatWorkspace.selectors";
import { useChatDialogs } from "./useChatDialogs";
import { useChatSelectors } from "./useChatSelectors";
import { createChatActions } from "./useChatActions";
import { useChatEffects } from "./useChatEffects";
import { createChatMenu } from "./useChatMenu";

/**
 * One conversation's state, for one device.
 *
 * The workspace no longer owns "which conversation is open": that is the route
 * (/devices/:id) and the device list, so this hook is handed the peer and keeps
 * only what belongs to the thread - its timeline, its draft, its menu and its
 * four dialogs. That is also what lets the same thread appear inside a tab of
 * the device workspace without a second router.
 */
export function useChatWorkspace(props: { peer: PeerSummary | undefined }) {
  const engine = useEngine();
  const { t } = useI18n();

  const [hiddenMessages, setHiddenMessages] = createSignal<readonly string[]>([]);
  const [selectableMessage, setSelectableMessage] = createSignal<string | null>(null);

  const dialogs = useChatDialogs();

  const deviceId = () => props.peer?.device_id;
  const online = () => Boolean(props.peer?.online);
  const conversations = () => engine.chatConversations();
  const transfers = createMemo(() => engine.transfers());
  const peers = createMemo<PeerSummary[]>(() => engine.snapshot()?.peers ?? []);

  const messages = createMemo(() => {
    const id = deviceId();
    if (!id) return [];
    const hidden = hiddenMessages();
    return engine
      .chatMessages()
      .filter((message) => message.device_id === id && !hidden.includes(message.message_id));
  });

  // Reused across rebuilds so an unchanged message keeps its row object.
  const timelineCache = new Map<string, TimelineEntry>();
  let previousTimeline: TimelineEntry[] = [];
  const timeline = createMemo(() => {
    const id = deviceId();
    if (!id) return [];
    previousTimeline = buildTimeline(messages(), transfers(), id, timelineCache, previousTimeline);
    return previousTimeline;
  });

  const readings = useChatSelectors({ engine, t, conversations, transfers, peers });
  const { displayName, forwardTargets, trustedPeers } = readings;

  const actions = createChatActions({
    engine,
    t,
    selectedDeviceId: deviceId,
    selectedOnline: online,
    onCloseDelete: () => dialogs.setRemove(null),
    onCloseForwardFile: () => dialogs.setForwardFile(null),
    onCloseForwardText: () => dialogs.setForwardText(null),
    onSelectable: setSelectableMessage,
  });

  const menu = createChatMenu({
    t,
    hiddenMessages,
    onHideMessage: (messageId) => {
      // Hide optimistically, then delete from the runtime: a real delete also
      // removes the conversation preview that used to keep showing the text.
      setHiddenMessages([...hiddenMessages(), messageId]);
      const undoOptimisticHide = () =>
        setHiddenMessages(hiddenMessages().filter((id) => id !== messageId));
      void engine
        .deleteChat(messageId)
        .then((removed) => {
          if (!removed) undoOptimisticHide();
          return engine.refresh();
        })
        .catch((cause) => {
          undoOptimisticHide();
          toast.error(
            t("chat.deleteFailed", {
              message: cause instanceof Error ? cause.message : String(cause),
            }),
          );
        });
    },
    onDetails: dialogs.setDetails,
    onDeleteFile: dialogs.setRemove,
    onForwardFile: dialogs.setForwardFile,
    onForwardText: dialogs.setForwardText,
    onCopy: (message) => void actions.copy(message),
    onSelectText: (message) => actions.select(message),
    onClearSelection: () => setSelectableMessage(null),
  });

  useChatEffects({ engine, t, peer: props.peer });

  const onControl = (
    transfer: TransferSummary,
    action: Parameters<typeof engine.controlTransfer>[1],
  ) => commands.controlTransfer(engine, transfer, action);

  return {
    engine,
    peer: () => props.peer,
    deviceId,
    online,
    timeline,
    count: () => timeline().length,
    displayName,
    trustedPeers,
    forwardTargets,
    actions,
    menu: {
      target: menu.target as () => MenuTarget | null,
      setTarget: menu.setTarget,
      anchor: menu.anchor,
      actions: menu.actions,
      onFileLongPress: menu.onFileLongPress,
      onTextLongPress: menu.onTextLongPress,
      onTextAction: menu.onTextAction,
    },
    dialogs,
    selection: { selectable: selectableMessage, setSelectable: setSelectableMessage },
    onControl,
    clearSelection: () => setSelectableMessage(null),
  };
}
