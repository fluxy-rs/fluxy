import {
  commands,
  type ChatMessageView,
  type ClipboardReceivePolicy,
  type ClipboardShareView,
} from "../bindings";
import { unwrap } from "./client";

export async function openChat(deviceId: string): Promise<void> {
  unwrap(await commands.chatOpen(deviceId));
}

export async function sendChatMessage(deviceId: string, text: string): Promise<ChatMessageView> {
  return unwrap(await commands.chatSend(deviceId, text));
}

export async function retryChatMessage(
  deviceId: string,
  messageId: string,
): Promise<ChatMessageView> {
  return unwrap(await commands.chatRetry(deviceId, messageId));
}

export async function deleteChatMessage(messageId: string): Promise<boolean> {
  return unwrap(await commands.chatDelete(messageId));
}

export async function shareClipboard(deviceId: string): Promise<ClipboardShareView> {
  return unwrap(await commands.clipboardShare(deviceId));
}

export async function acceptClipboard(
  deviceId: string,
  offerId: string,
): Promise<ClipboardShareView> {
  return unwrap(await commands.clipboardAccept(deviceId, offerId));
}

export async function rejectClipboard(
  deviceId: string,
  offerId: string,
): Promise<ClipboardShareView> {
  return unwrap(await commands.clipboardReject(deviceId, offerId));
}

export async function setClipboardPolicy(
  deviceId: string,
  policy: ClipboardReceivePolicy,
): Promise<void> {
  unwrap(await commands.clipboardSetPolicy(deviceId, policy));
}
