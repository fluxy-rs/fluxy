import { Show } from "solid-js";
import type { ChatMessageView } from "../../bindings";
import { useI18n } from "../../i18n";
import { formatClock } from "../../lib/format";
import { createLongPress } from "../../lib/long-press";
import { Bubble, BubbleContent } from "@neut/ui/components/bubble";
import { ContextMenu, ContextMenuTrigger } from "@neut/ui/components/context-menu";
import { Message, MessageContent } from "@neut/ui/components/message";
import type { TextMenuAction } from "./ChatWorkspace.types";
import { errorLabel, statusLabel } from "./ChatWorkspace.utils";
import { ChatMarkdown } from "./ChatMarkdown";
import { TextBubbleMenu } from "./TextBubbleMenu";
import { localeTagOf } from "../../lib/script";

/** A text message, with its delivery state and a retry when it failed. */
export function TextBubble(props: {
  message: ChatMessageView;
  peerName: string;
  peerOnline: boolean;
  retrying: boolean;
  selectable: boolean;
  desktopMenuDisabled: boolean;
  onLongPress: (event: PointerEvent) => void;
  onMenu: (event: MouseEvent) => void;
  onAction: (action: TextMenuAction) => void;
  onRetry: () => void;
}) {
  const { t, locale } = useI18n();
  // A touch or pen long press on a desktop is handled by the ContextMenuTrigger
  // and opens the same vertical menu as a right-click. Only the disabled
  // (phone/web) path falls back to the floating MessageActions panel.
  const press = createLongPress((event) => {
    if (props.desktopMenuDisabled) props.onLongPress(event);
  });
  const sent = () => props.message.direction === "sent";

  return (
    <Message align={sent() ? "end" : "start"}>
      <MessageContent>
        {/* A mouse opens the vertical context menu, and a desktop touch/pen
            long press does the same through its trigger. On mobile and the web
            the desktop menu is disabled, so right-click and long press keep
            the floating MessageActions panel. */}
        <ContextMenu disabled={props.desktopMenuDisabled}>
          <ContextMenuTrigger class="flex w-full min-w-0 flex-col">
            <Bubble
              variant={sent() ? "default" : "muted"}
              data-message-id={props.message.message_id}
              // Without these the WebView starts its own text selection on a long
              // press and shows a system toolbar instead of this menu.
              class={[
                "select-none [-webkit-touch-callout:none]",
                { "select-text": props.selectable },
              ]}
              // Touch long-presses and the browser context menu are suppressed:
              // the former opens MessageActions, the latter would hide the app
              // actions. A mouse right-click is left to the ContextMenuTrigger.
              onContextMenu={(event) => {
                const pointer = event as PointerEvent;
                const touch =
                  pointer.pointerType !== undefined &&
                  pointer.pointerType !== "" &&
                  pointer.pointerType !== "mouse";
                if (touch) {
                  event.preventDefault();
                  return;
                }
                if (props.desktopMenuDisabled) {
                  event.preventDefault();
                  props.onMenu(event);
                }
              }}
              onPointerDown={(event) => press.start(event)}
              onPointerMove={(event) => press.move(event)}
              onPointerUp={press.cancel}
              onPointerCancel={press.cancel}
            >
              <BubbleContent class="px-3 py-2 text-body wrap-break-word">
                <ChatMarkdown
                  text={props.message.text}
                  data-locale={localeTagOf(props.message.text)}
                />
              </BubbleContent>
            </Bubble>
          </ContextMenuTrigger>
          <TextBubbleMenu onAction={props.onAction} />
        </ContextMenu>
        <div
          class={[
            "flex flex-wrap items-center gap-2 text-label text-muted-foreground",
            { "self-end": sent(), "flex-row-reverse": sent() },
          ]}
        >
          <time class="font-mono text-label">
            {formatClock(props.message.created_at_ms, locale())}
          </time>
          <span class={{ "font-semibold": props.message.state === "failed" }}>
            {statusLabel(props.message, t)}
          </span>
          <Show when={props.message.state === "failed" && props.message.retryable}>
            <button
              type="button"
              class="text-xs text-primary underline-offset-2 hover:underline"
              disabled={props.retrying || !props.peerOnline}
              title={!props.peerOnline ? t("chat.offlineHint") : undefined}
              aria-label={t("chat.retryAria", { name: props.peerName })}
              onClick={() => props.onRetry()}
            >
              {props.retrying ? t("chat.retrying") : t("chat.retry")}
            </button>
          </Show>
          <Show when={props.message.state === "failed" && props.message.error_message}>
            <p class="text-label text-destructive">{errorLabel(props.message, t)}</p>
          </Show>
        </div>
      </MessageContent>
    </Message>
  );
}
