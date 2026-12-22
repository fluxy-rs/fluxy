import {
  commands,
  type DeviceAutoAccept,
  type RegisteredFileView,
  type RegisteredFolderView,
  type SettingsSnapshot,
  type TransferAction,
  type TransferSummary,
} from "../bindings";
import { unwrap } from "./client";

export async function pickFile(title: string | null): Promise<RegisteredFileView | null> {
  return unwrap(await commands.pickFile(title));
}

/** Pick one folder and register it for a batch send. */
export async function pickFolder(title: string | null): Promise<RegisteredFolderView | null> {
  return unwrap(await commands.pickFolder(title));
}

export async function pickFiles(title: string | null): Promise<RegisteredFileView[]> {
  return unwrap(await commands.pickFiles(title));
}

export async function registerFile(path: string): Promise<RegisteredFileView> {
  return unwrap(await commands.registerFile(path));
}

export async function startTransfer(deviceId: string, fileId: string): Promise<TransferSummary> {
  return unwrap(await commands.startTransfer(deviceId, fileId));
}

/** Queue one transfer per file of a registered folder. */
export async function startFolder(deviceId: string, folderId: string): Promise<TransferSummary[]> {
  return unwrap(await commands.startFolder(deviceId, folderId));
}

export async function startTransfers(
  deviceId: string,
  fileIds: string[],
): Promise<TransferSummary[]> {
  return unwrap(await commands.startTransfers(deviceId, fileIds));
}

export async function respondTransfer(
  transferId: string,
  accepted: boolean,
): Promise<TransferSummary> {
  return unwrap(await commands.transferRespond(transferId, accepted));
}

export async function controlTransfer(
  transferId: string,
  action: TransferAction,
): Promise<TransferSummary> {
  return unwrap(await commands.transferControl(transferId, action));
}

/// Open a completed receive in whatever the OS associates with it.
export async function openReceived(transferId: string): Promise<void> {
  unwrap(await commands.transferOpen(transferId));
}

/// Show a finished transfer's file in the platform's file manager.
export async function revealTransfer(transferId: string): Promise<void> {
  unwrap(await commands.transferReveal(transferId));
}

/// Delete the local file behind a finished transfer.
export async function deleteTransferFile(transferId: string): Promise<void> {
  unwrap(await commands.transferDeleteFile(transferId));
}

/// Send the same file to another trusted device.
export async function forwardTransfer(
  transferId: string,
  deviceId: string,
): Promise<TransferSummary[]> {
  return unwrap(await commands.transferForward(transferId, deviceId));
}

export async function listTransfers(): Promise<TransferSummary[]> {
  return unwrap(await commands.transfersList());
}

export async function setTransferConcurrency(limit: number): Promise<SettingsSnapshot> {
  return unwrap(await commands.setTransferConcurrency(limit));
}

export async function setDeviceAutoAccept(
  deviceId: string,
  policy: DeviceAutoAccept,
): Promise<void> {
  unwrap(await commands.deviceSetAutoAccept(deviceId, policy));
}
