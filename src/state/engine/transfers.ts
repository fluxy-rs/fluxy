import type { Accessor, Setter } from "solid-js";

import type {
  AppEventEnvelope,
  AppSnapshot,
  RegisteredFileView,
  RegisteredFolderView,
  TransferSummary,
} from "../../bindings";
import { mergeTransferBatch } from "../../lib/transfers";

type TransferEventData = Extract<AppEventEnvelope["event"], { category: "transfer" }>["data"];

/** A batch of files and folders the OS dropped on the window. */
export interface TransferDrop {
  files: RegisteredFileView[];
  /** Dropped folders, already scanned; each becomes a batch. */
  folders: RegisteredFolderView[];
  rejected: string[];
  skipped: number;
}

/** The signals the transfer handlers write to; owned by EngineProvider. */
export interface TransferStore {
  setSnapshot: Setter<AppSnapshot | null>;
  transfers: Accessor<TransferSummary[]>;
  setDragActive: Setter<boolean>;
  setDrop: Setter<TransferDrop | null>;
}

export function upsertTransfer(store: TransferStore, next: TransferSummary) {
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    const transfers = [...previous.transfers];
    const index = transfers.findIndex((item) => item.transfer_id === next.transfer_id);
    if (index >= 0) {
      const existing = transfers[index];
      if (next.updated_at_ms < existing.updated_at_ms) return previous;
      // offered/queued/prepared events do not carry batch metadata. Copying
      // their nulls over the row from the command response split a folder into
      // unrelated single-file transfers in the UI.
      transfers[index] = {
        ...existing,
        ...next,
        batch_id: next.batch_id ?? existing.batch_id,
        batch_root: next.batch_root ?? existing.batch_root,
        relative_path: next.relative_path ?? existing.relative_path,
      };
    } else {
      transfers.unshift(next);
    }
    return { ...previous, transfers };
  });
}

/** Apply a command's whole batch with one snapshot replacement. */
export function upsertTransfers(store: TransferStore, next: TransferSummary[]) {
  if (next.length === 0) return;
  store.setSnapshot((previous) =>
    previous ? { ...previous, transfers: mergeTransferBatch(previous.transfers, next) } : previous,
  );
}

export function patchTransfer(
  store: TransferStore,
  transferId: string,
  patch: Partial<TransferSummary>,
) {
  store.setSnapshot((previous) => {
    if (!previous) return previous;
    let found = false;
    const transfers = previous.transfers.map((item) => {
      if (item.transfer_id !== transferId) return item;
      found = true;
      return { ...item, ...patch };
    });
    return found ? { ...previous, transfers } : previous;
  });
}

type NewTransferEvent = Extract<
  TransferEventData,
  { type: "offered" } | { type: "queued" } | { type: "prepared" }
>;

/** The row the first event of a transfer creates. */
function newTransfer(data: NewTransferEvent, state: TransferSummary["state"]): TransferSummary {
  return {
    transfer_id: data.transfer_id,
    device_id: data.device_id,
    device_name: data.device_name,
    direction: data.type === "offered" ? "receive" : data.direction,
    state,
    file_name: data.file_name,
    bytes_total: data.type === "offered" ? data.file_size : data.total_bytes,
    bytes_done: 0,
    bytes_per_second: 0,
    total_files: data.total_files,
    batch_id: null,
    batch_root: null,
    relative_path: null,
    error_code: null,
    error_code_number: null,
    error_message: null,
    retryable: false,
    created_at_ms: Date.now(),
    updated_at_ms: Date.now(),
  };
}

export function applyTransferEvent(store: TransferStore, data: TransferEventData) {
  switch (data.type) {
    case "offered":
      upsertTransfer(store, newTransfer(data, "offered"));
      break;
    case "queued":
      upsertTransfer(store, newTransfer(data, "queued"));
      break;
    case "prepared":
      upsertTransfer(store, newTransfer(data, "preparing"));
      break;
    case "drag_hover":
      store.setDragActive(data.active);
      break;
    case "files_dropped":
      store.setDrop({
        files: data.files,
        folders: data.folders,
        rejected: data.rejected,
        skipped: data.skipped,
      });
      break;
    case "progress":
      patchTransfer(store, data.transfer_id, {
        state: "transferring",
        bytes_done: data.bytes_done,
        bytes_total: data.bytes_total,
        bytes_per_second: data.bytes_per_second,
        updated_at_ms: Date.now(),
      });
      break;
    case "paused":
      patchTransfer(store, data.transfer_id, {
        state: "paused",
        bytes_per_second: 0,
        updated_at_ms: Date.now(),
      });
      break;
    case "resumed":
      patchTransfer(store, data.transfer_id, {
        state: "transferring",
        updated_at_ms: Date.now(),
      });
      break;
    case "completed":
      // Read the row inside the setter: Solid queues signal writes, so
      // store.transfers() here can predate the last progress and its bytes_done 0.
      store.setSnapshot((previous) => {
        if (!previous) return previous;
        let found = false;
        const transfers = previous.transfers.map((item) => {
          if (item.transfer_id !== data.transfer_id) return item;
          found = true;
          return {
            ...item,
            state: "completed" as const,
            bytes_done: item.bytes_total,
            bytes_per_second: 0,
            updated_at_ms: Date.now(),
          };
        });
        return found ? { ...previous, transfers } : previous;
      });
      break;
    case "cancelled":
      patchTransfer(store, data.transfer_id, {
        state: "cancelled",
        bytes_per_second: 0,
        updated_at_ms: Date.now(),
      });
      break;
    case "failed":
      patchTransfer(store, data.transfer_id, {
        state: "failed",
        bytes_per_second: 0,
        error_code: data.code,
        error_message: data.message,
        retryable: data.retryable,
        updated_at_ms: Date.now(),
      });
      break;
    case "file_access_required":
      // File access recovery arrives with the file policy milestone (M2-10).
      break;
  }
}
