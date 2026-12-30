import { invoke } from "@tauri-apps/api/core";

import {
  commands,
  type NetworkStatusView,
  type RegisteredFileView,
  type SettingsSnapshot,
  type ShellLabels,
  type SystemInsets,
} from "../bindings";
import { unwrap } from "./client";

export async function setShellLabels(labels: ShellLabels): Promise<void> {
  unwrap(await commands.shellSetLabels(labels));
}

export async function getDiscoveryDiagnostics(): Promise<NetworkStatusView> {
  return unwrap(await commands.discoveryDiagnostics());
}

/**
 * Choose which interface and address the listener binds for this run.
 * "auto" follows the default route and re-selects on a network change;
 * "manual" pins one interface and address until it disappears, then falls back
 * to automatic selection. The choice is not persisted. Switching drops current
 * sessions and pauses active transfers, which resume from their checkpoints.
 */
export async function setNetworkSelection(
  mode: "auto" | "manual",
  interfaceId: string | null,
  address: string | null,
): Promise<NetworkStatusView> {
  return unwrap(await commands.setNetworkSelection(mode, interfaceId, address));
}

/**
 * Persist which address family automatic selection prefers. Standard preference
 * setting (IPv4 first by default); unlike a manual pick it survives a restart.
 */
export async function setIpPreference(preference: "ipv4" | "ipv6"): Promise<NetworkStatusView> {
  return unwrap(await commands.setIpPreference(preference));
}

/** Paint the window behind the status bar to match the page background. */
export async function setChromeColor(color: string): Promise<void> {
  unwrap(await commands.setChromeColor(color));
}

/** System bar insets, so a mobile page pads itself out of the OS chrome. */
export async function systemInsets(): Promise<SystemInsets> {
  return unwrap(await commands.systemInsets());
}

/** Recent application log lines, oldest first. */
export async function appLogTail(limit = 200): Promise<string[]> {
  return unwrap(await commands.appLogTail(limit));
}

/** Open the runtime log directory in the platform file manager (desktop only). */
export async function openLogDir(): Promise<void> {
  unwrap(await commands.openLogDir());
}

/** Whether Android lets the app use the local network (mobile only). */
export async function localNetworkGranted(): Promise<boolean> {
  const state = await invoke<{ granted: boolean }>("plugin:fluxy-mobile|local_network_granted");
  return state.granted;
}

/** Choose where received files land. An empty value restores the default. */
export async function setReceiveDir(directory: string | null): Promise<SettingsSnapshot> {
  return unwrap(await commands.setReceiveDir(directory));
}

/** Open the folder picker; null means the dialog was dismissed. */
export async function pickReceiveDir(title: string | null): Promise<string | null> {
  return unwrap(await commands.pickReceiveDir(title));
}

export async function setDeviceName(name: string): Promise<SettingsSnapshot> {
  return unwrap(await commands.setDeviceName(name));
}

export async function setAutoAccept(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setAutoAccept(enabled));
}

/**
 * Turn the automatic clipboard watcher on or off. It is off by default: when it
 * is on the backend reads the clipboard every 300 ms and offers a stable,
 * locally-authored value to online trusted devices.
 */
export async function setAutoClipboard(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setAutoClipboard(enabled));
}

/**
 * Register or remove the login item. The login item starts the app with
 * --hidden, so a login start lands in the tray and keeps receiving.
 */
export async function setAutostart(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setAutostart(enabled));
}

/** Open the platform picker and register the chosen file (mobile only). */
export async function pickSourceFile(): Promise<RegisteredFileView | null> {
  const result = unwrap(await commands.pickSourceFile());
  return result ?? null;
}

/**
 * Copy a received file into the platform's public downloads (mobile only).
 * Returns the URI the platform handed back.
 */
export async function exportFile(path: string, name: string, mime: string): Promise<string> {
  return invoke<string>("plugin:fluxy-mobile|fs_export", { path, name, mime });
}

/** Register a content URI that was already handed to us (mobile only). */
export async function openSourceFile(uri: string): Promise<RegisteredFileView | null> {
  // Goes through the shell, not the plugin: the plugin only opens the
  // descriptor, and a file without an id cannot be sent.
  return unwrap(await commands.openSharedSource(uri));
}

/** Files shared into the app, plus any device a deep link named (mobile only). */
export async function sharedFiles(): Promise<{
  uris: string[];
  device: string | null;
}> {
  const batch = await invoke<{
    files?: { uri: string }[];
    device?: string | null;
  }>("plugin:fluxy-mobile|shared_files");
  return {
    uris: (batch.files ?? []).map((entry) => entry.uri),
    device: batch.device ?? null,
  };
}

/** Free bytes on the volume that receives files (mobile only). */
export async function storageAvailable(): Promise<number> {
  return invoke<number>("plugin:fluxy-mobile|storage_available");
}
