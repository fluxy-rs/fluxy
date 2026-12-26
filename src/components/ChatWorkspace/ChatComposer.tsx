import { Paperclip, Send, Clipboard } from "../../lib/icons";
import { Button, Textarea } from "../../ui";
import { useI18n } from "../../i18n";

/**
 * The composer: text, a file, or the clipboard, from one place.
 *
 * It is rendered only while the device is reachable. Every control in the row
 * needs a live session: text is refused by `canSend`, and attaching a file
 * fails with `peer_offline` because the runtime has no peer to queue against.
 * Showing the row anyway would be three controls whose only outcome is an
 * error, so the conversation replaces it with an explanation instead.
 */
export function ChatComposer(props: {
  draft: string;
  sending: boolean;
  canSend: boolean;
  onDraft: (value: string) => void;
  onSend: () => void;
  onAttach: () => void;
  onClipboard: () => void;
}) {
  const { t } = useI18n();

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Enter" || event.shiftKey) return;
    // An IME commits the candidate with Enter. Sending here discarded the
    // half-converted text the user was still choosing from.
    if (event.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    props.onSend();
  };

  return (
    <div class="flex shrink-0 items-end gap-2 border-t border-border bg-card p-2.5">
      <div class="flex shrink-0 items-center gap-0.5 pb-0.5">
        <button
          type="button"
          class="grid size-9 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          aria-label={t("devices.attachAction")}
          title={t("devices.attachAction")}
          onClick={() => props.onAttach()}
        >
          <Paperclip size={18} aria-hidden="true" />
        </button>
        <button
          type="button"
          class="grid size-9 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          aria-label={t("clipboard.sendButton")}
          title={t("clipboard.sendButton")}
          onClick={() => props.onClipboard()}
        >
          <Clipboard size={18} aria-hidden="true" />
        </button>
      </div>

      <Textarea
        class="min-h-9 max-h-40 flex-1 resize-none"
        value={props.draft}
        onInput={(event: InputEvent & { currentTarget: HTMLTextAreaElement }) =>
          props.onDraft(event.currentTarget.value)
        }
        onKeyDown={onKeyDown}
        placeholder={t("chat.placeholder")}
        aria-label={t("chat.placeholder")}
        title={t("chat.enterHint")}
        rows={1}
        // `disabled` moves focus out of the textarea, so pressing Enter to send
        // dropped the cursor and the next keys went nowhere. readOnly blocks
        // edits without taking the focus away.
        readonly={props.sending}
        aria-busy={props.sending ? "true" : "false"}
      />

      <Button
        size="sm"
        variant="primary"
        class="mb-0.5 shrink-0"
        disabled={!props.canSend}
        onClick={() => props.onSend()}
        icon={<Send size={15} />}
      >
        {props.sending ? t("chat.sending") : t("chat.send")}
      </Button>
    </div>
  );
}
