import type { Setter } from "solid-js";

import type {
  AppEventEnvelope,
  AppSnapshot,
  ChatConversationView,
  ChatMessageView,
} from "../../bindings";
import type { ChatBuffer } from "../chat-buffers";

type ChatEventData = Extract<AppEventEnvelope["event"], { category: "chat" }>["data"];

/** The signals the chat handlers write to; owned by EngineProvider. */
export interface ChatStore {
  setSnapshot: Setter<AppSnapshot | null>;
  /** Messages patched before the snapshot knows them. */
  buffers: ChatBuffer;
}

function updateConversation(
  store: ChatStore,
  deviceId: string,
  patch: Partial<ChatConversationView>,
) {
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    const conversations = previous.chat.conversations.map((item) =>
      item.device_id === deviceId ? { ...item, ...patch } : item,
    );
    return {
      ...previous,
      chat: { ...previous.chat, conversations },
    };
  });
}

export function upsertMessage(store: ChatStore, initial: ChatMessageView) {
  const message = { ...initial, ...store.buffers.get(initial.message_id) };
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    store.buffers.delete(message.message_id);
    const messages = [...previous.chat.messages];
    const index = messages.findIndex((item) => item.message_id === message.message_id);
    if (index >= 0) {
      const existing = messages[index];
      const merged = { ...existing, ...message };
      // A command response can race the delivery event. Never roll a
      // message that already reached the peer back to "sending".
      if (
        message.state === "sending" &&
        (existing.state === "delivered" || existing.state === "received")
      ) {
        merged.state = existing.state;
        merged.error_code = existing.error_code;
        merged.error_message = existing.error_message;
        merged.retryable = existing.retryable;
      }
      messages[index] = merged;
    } else {
      messages.push(message);
    }
    const conversations = previous.chat.conversations.map((item) =>
      item.device_id === message.device_id
        ? {
            ...item,
            last_message: message.text.slice(0, 96),
            last_at_ms: Math.max(item.last_at_ms, message.created_at_ms),
            online: true,
            session_state: message.direction === "received" ? "connected" : item.session_state,
          }
        : item,
    );
    return { ...previous, chat: { ...previous.chat, messages, conversations } };
  });
}

export function patchMessage(store: ChatStore, messageId: string, patch: Partial<ChatMessageView>) {
  let found = false;
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    const messages = previous.chat.messages.map((item) => {
      if (item.message_id !== messageId) return item;
      found = true;
      return { ...item, ...patch };
    });
    return found ? { ...previous, chat: { ...previous.chat, messages } } : previous;
  });
  if (!found) {
    store.buffers.set(messageId, { ...store.buffers.get(messageId), ...patch });
  }
}

export function applyChatEvent(store: ChatStore, data: ChatEventData) {
  switch (data.type) {
    case "connecting":
      updateConversation(store, data.device_id, { session_state: "connecting" });
      break;
    case "connected":
      updateConversation(store, data.device_id, {
        session_state: "connected",
        online: true,
      });
      break;
    case "disconnected":
      updateConversation(store, data.device_id, { session_state: "idle" });
      break;
    case "received":
      upsertMessage(store, {
        message_id: data.message_id,
        device_id: data.device_id,
        direction: "received",
        text: data.text,
        state: "received",
        created_at_ms: data.received_at_ms,
        sequence: 0,
        copy_hint: data.copy_hint,
        error_code: null,
        error_message: null,
        retryable: false,
      });
      break;
    case "delivered":
      patchMessage(store, data.message_id, { state: "delivered" });
      break;
    case "failed":
      patchMessage(store, data.message_id, {
        state: "failed",
        error_code: data.code,
        error_message: data.message,
        retryable: data.retryable,
      });
      break;
  }
}
