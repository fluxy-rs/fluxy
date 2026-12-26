import {
  deleteChatMessage as deleteChatCommand,
  openChat as openChatCommand,
  retryChatMessage as retryChatCommand,
  sendChatMessage as sendChatCommand,
} from "../../../api/engine";
import type { ChatMessageView } from "../../../bindings";
import { type ChatStore, upsertMessage } from "../chat";

export interface ChatCommands {
  openChat: (deviceId: string) => Promise<void>;
  sendChat: (deviceId: string, text: string) => Promise<ChatMessageView>;
  retryChat: (deviceId: string, messageId: string) => Promise<ChatMessageView>;
  deleteChat: (messageId: string) => Promise<boolean>;
}

export function createChatCommands(store: ChatStore): ChatCommands {
  return {
    openChat: (deviceId) => openChatCommand(deviceId),
    async sendChat(deviceId, text) {
      const message = await sendChatCommand(deviceId, text);
      upsertMessage(store, message);
      return message;
    },
    async retryChat(deviceId, messageId) {
      const message = await retryChatCommand(deviceId, messageId);
      upsertMessage(store, message);
      return message;
    },
    async deleteChat(messageId) {
      return deleteChatCommand(messageId);
    },
  };
}
