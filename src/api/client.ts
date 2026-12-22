import { Channel, invoke } from "@tauri-apps/api/core";

import {
  type AppEventEnvelope,
  type AppSnapshot,
  commands,
  type EngineStatusView,
  type IpcError,
  type SubscriptionInfo,
} from "../bindings";

export class EngineApiError extends Error {
  readonly code: string;
  readonly codeNumber: number;
  readonly retryable: boolean;

  constructor(error: IpcError) {
    super(error.message);
    this.name = "EngineApiError";
    this.code = error.code;
    this.codeNumber = error.code_number;
    this.retryable = error.retryable;
  }
}

type CommandResult<T> = { status: "ok"; data: T } | { status: "error"; error: IpcError };

export function unwrap<T>(result: CommandResult<T>): T {
  if (result.status === "ok") {
    return result.data;
  }
  throw new EngineApiError(result.error);
}

export function isDesktopRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/// The device a tapped notification belongs to, once. Null when none was
/// recorded; the caller falls back to the message list.
export async function takeOpenChatDevice(): Promise<string | null> {
  if (!isDesktopRuntime()) return null;
  const result = await invoke<{ device: string | null }>("plugin:fluxy-mobile|open_chat", {});
  return result.device;
}

export async function getEngineStatus(): Promise<EngineStatusView> {
  return unwrap(await commands.engineStatus());
}

export async function getStateSnapshot(): Promise<AppSnapshot> {
  return unwrap(await commands.stateSnapshot());
}

export async function subscribeEvents(
  onEvent: (event: AppEventEnvelope) => void,
): Promise<SubscriptionInfo> {
  const channel = new Channel<AppEventEnvelope>();
  channel.onmessage = onEvent;
  return unwrap(await commands.eventsSubscribe(channel));
}
