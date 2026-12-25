import { For, Show } from "solid-js";
import { MessageCircle } from "../../lib/icons";
import {
  MessageScroller,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerProvider,
  MessageScrollerViewport,
} from "@neut/ui/components/message-scroller";
import { useI18n } from "../../i18n";
import { EmptyPane } from "../EmptyPane";
import { TimelineRow } from "./TimelineRow";
import type { TimelineProps } from "./ChatTimeline.types";
import { useFollowTail } from "./useFollowTail";
import { timelineKey } from "./ChatWorkspace.selectors";

/**
 * The conversation itself: text and files in one stream, oldest first.
 *
 * Rows are keyed by id so a progress tick updates a card instead of remounting
 * it - a remount used to reset the scroll position mid-transfer - and the
 * scroller follows the tail unless the reader has scrolled away from it.
 */
export function ChatTimeline(props: TimelineProps) {
  const { t } = useI18n();
  let viewport: HTMLDivElement | undefined;

  useFollowTail({
    deviceId: () => props.deviceId,
    count: () => props.entries.length,
    viewport: () => viewport,
  });

  return (
    <Show
      when={props.entries.length > 0}
      fallback={
        <EmptyPane
          icon={<MessageCircle size={20} aria-hidden="true" />}
          // "Send the first message" is a lie about a device that cannot
          // receive one: when it is offline the pane explains the wait instead
          // of inviting an action that does not exist.
          title={props.peerOnline ? t("chat.noMessages") : t("chat.noMessagesOffline")}
          body={props.peerOnline ? t("chat.noMessagesBody") : t("chat.noMessagesOfflineBody")}
        />
      }
    >
      <MessageScrollerProvider autoScroll>
        <MessageScroller class="min-h-0 flex-1">
          <MessageScrollerViewport aria-label={t("chat.listAria")} ref={viewport}>
            <MessageScrollerContent class="gap-2.5 px-4 py-4">
              <For each={props.entries}>
                {(entry) => (
                  <MessageScrollerItem messageId={timelineKey(entry)}>
                    <TimelineRow
                      entry={entry}
                      peerName={props.peerName}
                      peerOnline={props.peerOnline}
                      busy={
                        props.busyTransferId !== null &&
                        entry.kind === "file" &&
                        entry.transfer.transfer_id === props.busyTransferId
                      }
                      retrying={
                        entry.kind === "text" &&
                        entry.message.message_id === props.retryingMessageId
                      }
                      selectable={
                        entry.kind === "text" &&
                        entry.message.message_id === props.selectableMessageId
                      }
                      desktopMenuDisabled={props.desktopMenuDisabled}
                      canForward={props.canForward}
                      onOpenFile={props.onOpenFile}
                      onRevealFile={props.onRevealFile}
                      onDeleteFile={props.onDeleteFile}
                      onDetailsFile={props.onDetailsFile}
                      onForwardFile={props.onForwardFile}
                      onFileLongPress={props.onFileLongPress}
                      onTextLongPress={props.onTextLongPress}
                      onTextAction={props.onTextAction}
                      onControl={props.onControl}
                      onRetry={props.onRetry}
                    />
                  </MessageScrollerItem>
                )}
              </For>
            </MessageScrollerContent>
          </MessageScrollerViewport>
        </MessageScroller>
      </MessageScrollerProvider>
    </Show>
  );
}
