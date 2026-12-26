import { onSettled } from "solid-js";
import type { RegisteredFileView } from "../bindings";
import { takeOpenChatDevice } from "../api/engine";
import { useI18n } from "../i18n";
import type { useEngine } from "../state/engine";
import { toast } from "../ui";

type Engine = ReturnType<typeof useEngine>;

/**
 * What another app can push into Fluxy, and what the page does about it.
 *
 * Two channels arrive here: a chat notification deep link (fluxy://chat), and
 * a share from the system sheet, which hands over content URIs and no
 * destination. Neither is delivered by an event on this build, so the queue is
 * drained on mount, on visibility change, and on a poll - a share into the
 * already-foreground app arrives through onNewIntent while document.hidden
 * stays false the whole time, so visibility alone would miss it.
 */
export function useIncomingShare(input: {
  engine: Engine;
  onOpenChat: (deviceId: string) => void;
  onShared: (files: RegisteredFileView[], device: string | null) => void;
  /// Desktop has neither channel; the shell mounts this everywhere.
  enabled: () => boolean;
}) {
  const { t } = useI18n();
  onSettled(() => {
    if (!input.enabled()) return;

    const checkOpenChat = async () => {
      try {
        const deviceId = await takeOpenChatDevice();
        if (deviceId) input.onOpenChat(deviceId);
      } catch {
        // A failed drain is not worth a banner; the next poll tries again.
      }
    };

    const drainShared = async () => {
      try {
        const { uris, device } = await input.engine.sharedFiles();
        if (uris.length === 0) return;
        const registered: RegisteredFileView[] = [];
        let failed = 0;
        for (const uri of uris) {
          try {
            const view = await input.engine.openSourceFile(uri);
            if (view) registered.push(view);
            else failed += 1;
          } catch {
            // One unreadable URI must not throw away every file the share
            // already handed us; Kotlin has already cleared the pending share.
            failed += 1;
          }
        }
        if (failed > 0) {
          toast.error(t("mobile.shareOpenFailed", { count: failed }));
        }
        if (registered.length > 0) input.onShared(registered, device);
      } catch (error) {
        console.warn("[share] failed", error);
      }
    };

    const onVisible = () => {
      void checkOpenChat();
      if (!document.hidden) void drainShared();
    };

    void checkOpenChat();
    void drainShared();
    document.addEventListener("visibilitychange", onVisible);
    const timer = window.setInterval(() => {
      void checkOpenChat();
      void drainShared();
    }, 2500);

    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  });
}
