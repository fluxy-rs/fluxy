import type { AppSnapshot, ChatMessageView } from "../bindings";

/** A delivery state that arrived for a message the snapshot does not carry yet. */
export type ChatBuffer = Map<string, Partial<ChatMessageView>>;

/**
 * Re-apply the buffered delivery states on top of a fresh snapshot.
 *
 * A command response and a delivery event race: the snapshot may have been
 * captured before the peer's acknowledgement, so the buffered state wins until
 * the snapshot itself reports it.
 */
export function mergeChatBuffers(buffers: ChatBuffer, next: AppSnapshot): AppSnapshot {
  if (buffers.size === 0) return next;
  const messages = next.chat.messages.map((message) => {
    const patch = buffers.get(message.message_id);
    if (!patch) return message;
    return { ...message, ...patch };
  });
  return { ...next, chat: { ...next.chat, messages } };
}

/** Drop the buffers the snapshot has caught up with. */
export function pruneChatBuffers(buffers: ChatBuffer, next: AppSnapshot): void {
  for (const [messageId, patch] of buffers) {
    const message = next.chat.messages.find((item) => item.message_id === messageId);
    if (message && message.state === patch.state) {
      buffers.delete(messageId);
    }
  }
}
