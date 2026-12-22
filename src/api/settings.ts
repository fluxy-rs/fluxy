import type { SettingsSnapshot } from "../bindings";
import { commands } from "../bindings";
import { unwrap } from "./engine";

/** Desktop notifications for chat, clipboard and transfer events. */
export async function setNotifications(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setNotifications(enabled));
}

/**
 * Write debug-level logs: the per-transfer steps and platform decisions support
 * asks for. The filter is reloaded, so it takes effect without a restart.
 */
export async function setDebugLogging(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setDebugLogging(enabled));
}
