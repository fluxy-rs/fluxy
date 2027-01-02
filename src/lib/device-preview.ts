import type { ChatConversationView, TransferSummary } from "../bindings";

/** What a device row says happened last, plus the last text alone for ordering. */
export type DevicePreview = {
  label: string | null;
  at: number;
  file: boolean;
  /** Last text time. Ordering ignores files, so it cannot use at. */
  textAt: number;
};

/**
 * The last thing that happened with each device, whether text or a file.
 *
 * One pass for the whole list. Each row used to filter and sort the transfer
 * list itself, so a progress tick cost peers x transfers log transfers - and
 * the sort ran once per row per tick for a value only one row could use.
 */
export function buildPreviews(
  conversations: readonly ChatConversationView[],
  transfers: readonly TransferSummary[],
  lastFileLabel: (name: string) => string,
): Map<string, DevicePreview> {
  const byDevice = new Map<string, DevicePreview>();
  for (const conversation of conversations) {
    byDevice.set(conversation.device_id, {
      label: conversation.last_message ?? null,
      at: conversation.last_at_ms,
      file: false,
      textAt: conversation.last_at_ms,
    });
  }
  const latest = new Map<string, TransferSummary>();
  for (const transfer of transfers) {
    const current = latest.get(transfer.device_id);
    if (!current || transfer.created_at_ms > current.created_at_ms) {
      latest.set(transfer.device_id, transfer);
    }
  }
  for (const [deviceId, transfer] of latest) {
    const text = byDevice.get(deviceId);
    if (transfer.created_at_ms <= (text?.at ?? 0)) continue;
    byDevice.set(deviceId, {
      label: lastFileLabel(transfer.file_name),
      at: transfer.created_at_ms,
      file: true,
      textAt: text?.textAt ?? 0,
    });
  }
  return byDevice;
}
