import type { Setter } from "solid-js";

import {
  controlTransfer as controlTransferCommand,
  deleteTransferFile as deleteTransferFileCommand,
  forwardTransfer as forwardTransferCommand,
  openReceived as openReceivedCommand,
  respondTransfer as respondTransferCommand,
  revealTransfer as revealTransferCommand,
  setTransferConcurrency as setTransferConcurrencyCommand,
  startFolder as startFolderCommand,
  startTransfer as startTransferCommand,
  startTransfers as startTransfersCommand,
} from "../../../api/engine";
import type { SettingsSnapshot, TransferAction, TransferSummary } from "../../../bindings";
import { type TransferStore, upsertTransfer, upsertTransfers } from "../transfers";

export interface TransferCommandsDeps {
  store: TransferStore;
  setTransferBusy: Setter<string | null>;
}

export interface TransferCommands {
  startTransfer: (deviceId: string, fileId: string) => Promise<TransferSummary>;
  startFolder: (deviceId: string, folderId: string) => Promise<TransferSummary[]>;
  startTransfers: (deviceId: string, fileIds: string[]) => Promise<TransferSummary[]>;
  setTransferConcurrency: (limit: number) => Promise<SettingsSnapshot>;
  respondTransfer: (transferId: string, accepted: boolean) => Promise<TransferSummary>;
  controlTransfer: (transferId: string, action: TransferAction) => Promise<TransferSummary>;
  revealTransfer: (transferId: string) => Promise<void>;
  deleteTransferFile: (transferId: string) => Promise<void>;
  forwardTransfer: (transferId: string, deviceId: string) => Promise<TransferSummary[]>;
  openReceivedTransfer: (transferId: string) => Promise<void>;
  clearDrop: () => void;
}

export function createTransferCommands({
  store,
  setTransferBusy,
}: TransferCommandsDeps): TransferCommands {
  return {
    async startTransfer(deviceId, fileId) {
      const summary = await startTransferCommand(deviceId, fileId);
      upsertTransfer(store, summary);
      return summary;
    },
    async startFolder(deviceId, folderId) {
      const summaries = await startFolderCommand(deviceId, folderId);
      upsertTransfers(store, summaries);
      return summaries;
    },
    async startTransfers(deviceId, fileIds) {
      const summaries = await startTransfersCommand(deviceId, fileIds);
      upsertTransfers(store, summaries);
      return summaries;
    },
    async setTransferConcurrency(limit) {
      const settings = await setTransferConcurrencyCommand(limit);
      store.setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
      return settings;
    },
    async respondTransfer(transferId, accepted) {
      setTransferBusy(transferId);
      try {
        const summary = await respondTransferCommand(transferId, accepted);
        upsertTransfer(store, summary);
        return summary;
      } finally {
        setTransferBusy(null);
      }
    },
    async controlTransfer(transferId, action) {
      setTransferBusy(transferId);
      try {
        const summary = await controlTransferCommand(transferId, action);
        upsertTransfer(store, summary);
        return summary;
      } finally {
        setTransferBusy(null);
      }
    },
    revealTransfer: (transferId) => revealTransferCommand(transferId),
    deleteTransferFile: (transferId) => deleteTransferFileCommand(transferId),
    async forwardTransfer(transferId, deviceId) {
      const started = await forwardTransferCommand(transferId, deviceId);
      upsertTransfers(store, started);
      return started;
    },
    openReceivedTransfer: (transferId) => openReceivedCommand(transferId),
    clearDrop() {
      store.setDrop(null);
    },
  };
}
