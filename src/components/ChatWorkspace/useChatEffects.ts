import { createEffect, onSettled } from "solid-js";
import type { PeerSummary } from "../../bindings";
import type { useEngine } from "../../state/engine";
import type { useI18n } from "../../i18n";
import { toast } from "../../ui";

type Engine = ReturnType<typeof useEngine>;
type Translator = ReturnType<typeof useI18n>["t"];

/**
 * What a thread does without being asked: open a session when the peer comes
 * online, and claim anything that was dropped while it was on screen.
 *
 * Both used to live in a hook that also chose which conversation to show. That
 * choice is the route's now, so what is left is genuinely per-thread.
 */
export function useChatEffects(input: {
  engine: Engine;
  t: Translator;
  peer: PeerSummary | undefined;
}) {
  createEffect(
    () => {
      const peer = input.peer;
      return peer ? `${peer.device_id}:${peer.online}` : "";
    },
    () => {
      const peer = input.peer;
      if (!peer?.online) return;
      void input.engine.openChat(peer.device_id).catch(() => undefined);
    },
  );

  // A drop belongs to whatever device is on screen. The engine keeps the last
  // drop until something claims it, so a drop that lands while the thread is
  // closed is still there when it opens.
  createEffect(
    () => {
      const dropped = input.engine.drop();
      const peer = input.peer;
      if (!dropped || !peer) return null;
      return { dropped, deviceId: peer.device_id };
    },
    (pending) => {
      if (!pending) return;
      const { dropped, deviceId } = pending;
      input.engine.clearDrop();
      const fileIds = dropped.files.map((file) => file.file_id);
      const folderIds = dropped.folders.map((folder) => folder.folder_id);
      if (fileIds.length === 0 && folderIds.length === 0) return;
      void (async () => {
        try {
          if (fileIds.length > 0) await input.engine.startTransfers(deviceId, fileIds);
          for (const folderId of folderIds) {
            await input.engine.startFolder(deviceId, folderId);
          }
          const count = fileIds.length + folderIds.length;
          toast.success(
            count === 1
              ? input.t("chat.attachSent", {
                  name: dropped.files[0]?.name ?? dropped.folders[0]?.root_name ?? "",
                })
              : input.t("chat.attachSentMany", { count }),
          );
        } catch (cause) {
          toast.error(cause instanceof Error ? cause.message : String(cause));
        }
      })();
    },
  );

  // Nothing to settle; kept so a caller can await the first paint in tests.
  onSettled(() => undefined);
}
