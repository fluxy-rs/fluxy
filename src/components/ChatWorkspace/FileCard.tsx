import type { TransferAction, TransferSummary } from "../../bindings";
import { useI18n } from "../../i18n";
import { formatClock } from "../../lib/format";
import { createLongPress } from "../../lib/long-press";
import { Attachment } from "@neut/ui/components/attachment";
import { ContextMenu, ContextMenuTrigger } from "@neut/ui/components/context-menu";
import { Message, MessageContent } from "@neut/ui/components/message";
import { TransferActions } from "../TransferActions";
import { AttachmentSummary } from "./AttachmentSummary";
import { FileCardMenu } from "./FileCardMenu";
import { attachmentState } from "./ChatWorkspace.utils";

/**
 * A file in the conversation.
 *
 * It carries two menus for the same four choices: a right click on a machine
 * with a mouse, and a long press on a phone. The phone one is owned by the
 * workspace, because the panel it opens hangs over the whole conversation.
 */
export function FileCard(props: {
  transfer: TransferSummary;
  busy: boolean;
  canForward: boolean;
  desktopMenuDisabled: boolean;
  onOpen: () => void;
  onReveal: () => void;
  onDelete: () => void;
  onDetails: () => void;
  onForward: () => void;
  onLongPress: (event: PointerEvent) => void;
  onControl: (action: TransferAction) => void;
}) {
  const { t, locale } = useI18n();
  const press = createLongPress((event) => props.onLongPress(event));
  const sent = () => props.transfer.direction === "send";

  return (
    <Message align={sent() ? "end" : "start"}>
      <MessageContent>
        {/* Only a finished transfer has all four choices: there is nothing to
            reveal or forward while a file is still moving. */}
        <ContextMenu disabled={props.desktopMenuDisabled || props.transfer.state !== "completed"}>
          <ContextMenuTrigger
            // "contents" has no box, so keyboard focus/Tab skipped the trigger.
            // An inline-flex wrapper keeps the old shrink-wrapped layout and
            // lets Shift+F10 / the context-menu key open the file actions.
            class="inline-flex min-w-0 max-w-full flex-col"
            aria-haspopup="menu"
            aria-label={t("chat.fileActions")}
            // v0.1.0 runs this handler first and gives up when the event is
            // already default-prevented. The veto therefore belongs here, not
            // on the attachment inside: an inner handler runs first and would
            // cancel every menu. Only the disabled case suppresses, which is
            // also what keeps the WebView's own menu off a moving file.
            onContextMenu={(event) => {
              if (props.desktopMenuDisabled || props.transfer.state !== "completed") {
                event.preventDefault();
              }
            }}
          >
            <Attachment
              state={attachmentState(props.transfer.state)}
              onPointerDown={(event) => press.start(event)}
              onPointerMove={(event) => press.move(event)}
              onPointerUp={press.cancel}
              onPointerCancel={press.cancel}
              class="max-w-[min(22rem,80%)] cursor-pointer"
              role={openable(props.transfer) ? "button" : undefined}
              tabindex={openable(props.transfer) ? 0 : undefined}
              onClick={() => {
                if (openable(props.transfer)) props.onOpen();
              }}
              onKeyDown={(event) => {
                if (!openable(props.transfer)) return;
                if (event.key !== "Enter" && event.key !== " ") return;
                event.preventDefault();
                props.onOpen();
              }}
            >
              <AttachmentSummary transfer={props.transfer} />
            </Attachment>
          </ContextMenuTrigger>
          <FileCardMenu
            canForward={props.canForward}
            onReveal={() => props.onReveal()}
            onDelete={() => props.onDelete()}
            onDetails={() => props.onDetails()}
            onForward={() => props.onForward()}
          />
        </ContextMenu>
        <div
          class={[
            "flex flex-wrap items-center gap-2 text-label text-muted-foreground",
            { "self-end": sent(), "flex-row-reverse": sent() },
          ]}
        >
          <time class="font-mono text-label">
            {formatClock(props.transfer.created_at_ms, locale())}
          </time>
          <TransferActions
            transfer={props.transfer}
            busy={props.busy}
            onAction={(action) => props.onControl(action)}
          />
        </div>
      </MessageContent>
    </Message>
  );
}

// Only a received, finished file is worth opening: the sender's copy is
// already theirs, and a file still moving cannot be handed to another app.
function openable(transfer: TransferSummary) {
  return transfer.direction === "receive" && transfer.state === "completed";
}
