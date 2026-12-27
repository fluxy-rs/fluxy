import { createSignal } from "solid-js";
import type { RegisteredFileView } from "../bindings";
import { useI18n } from "../i18n";
import { useEngine } from "../state/engine";
import { toast } from "../ui";

type QueuedShare = { deviceId: string; files: RegisteredFileView[] };
type FailedShare = QueuedShare & { toastId: string };

/** Owns the incoming-share chooser state and its sequential auto-send queue. */
export function useIncomingShareQueue() {
  const engine = useEngine();
  const { t } = useI18n();
  const [files, setFiles] = createSignal<RegisteredFileView[] | null>(null);
  const [busy, setBusy] = createSignal(false);
  const queue: QueuedShare[] = [];
  // Queued sends that already failed. Native clears a share when it is handed
  // over, so a shifted entry must remain here (with its destination) for an
  // explicit retry rather than being silently lost.
  const failed: FailedShare[] = [];
  // Solid 2 batches signal writes, so busy() can still read true right after
  // setBusy(false). This synchronous flag is the actual reentry gate.
  let active = false;

  async function sendTo(deviceId: string, shared = files()) {
    if (!shared) return;
    // Any accepted attempt — chooser or the Retry toast — resolves all earlier
    // failures for this share. A failure of this attempt records a new entry.
    consumeFailed(shared);
    if (active) {
      queue.push({ deviceId, files: shared });
      return;
    }
    active = true;
    setBusy(true);
    try {
      await engine.startTransfers(
        deviceId,
        shared.map((file) => file.file_id),
      );
      toast.success(t("mobile.sent"));
      // A later share may have arrived while startTransfers was awaited. Only
      // clear the share this send owned; keep the newer one for device choice.
      setFiles((current) => (current === shared ? null : current));
    } catch (cause) {
      const failedShare: FailedShare = { deviceId, files: shared, toastId: "" };
      failed.push(failedShare);
      failedShare.toastId = toast.error(cause instanceof Error ? cause.message : String(cause), {
        action: {
          label: t("common.retry"),
          onClick: () => retryFailed(failedShare),
        },
        // A failed share is held until the user chooses Retry or dismisses it;
        // a finite toast would make the only control vanish after 12 seconds.
        duration: Number.POSITIVE_INFINITY,
        onDismiss: () => {
          const index = failed.indexOf(failedShare);
          if (index >= 0) failed.splice(index, 1);
        },
      });
    } finally {
      active = false;
      setBusy(false);
      const next = queue.shift();
      if (next) {
        // Do not put next.files back into the chooser: a newer undirected
        // share there must survive this automatic drain.
        void sendTo(next.deviceId, next.files);
      }
    }
  }

  function consumeFailed(shared: RegisteredFileView[]) {
    for (let index = failed.length - 1; index >= 0; index -= 1) {
      if (failed[index].files !== shared) continue;
      const [entry] = failed.splice(index, 1);
      toast.dismiss(entry.toastId);
    }
  }

  function retryFailed(entry: FailedShare): boolean {
    if (!failed.includes(entry)) return false;
    void sendTo(entry.deviceId, entry.files);
    return true;
  }

  function receive(shared: RegisteredFileView[], device: string | null) {
    const previous = files();
    if (previous && previous !== shared) {
      // The native queue is already drained when a new share arrives, so the
      // previous chooser contents would be lost without telling the user.
      toast.warning(t("mobile.shareReplaced"));
    }
    setFiles(shared);
    if (device) {
      // Solid 2 batches signal writes: files() is still the old value here,
      // so pass the just-arrived share explicitly instead of reading it.
      void sendTo(device, shared);
    }
  }

  function cancel() {
    const shown = files();
    if (shown) {
      const index = queue.findIndex((entry) => entry.files === shown);
      if (index >= 0) queue.splice(index, 1);
      consumeFailed(shown);
    }
    setFiles(null);
  }

  return { files, busy, sendTo, receive, cancel };
}
