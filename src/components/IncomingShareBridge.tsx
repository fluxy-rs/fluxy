import { useNavigate } from "@solidjs/router";
import { useEngine } from "../state/engine";
import { ShareTargetsDialog } from "./ShareTargetsDialog";
import { useIncomingShare } from "../pages/useIncomingShare";
import { useIncomingShareQueue } from "./useIncomingShareQueue";

/**
 * Where something shared into Fluxy goes.
 *
 * A share arrives as a pending intent, not an event, and does not reopen a
 * running app - so this sits above the routes. It also owns the chooser: the
 * user should be asked who to send to, not dropped on the device list where
 * the file they just picked is nowhere to be seen.
 */
export function IncomingShareBridge() {
  const engine = useEngine();
  const navigate = useNavigate();
  const { files, busy, sendTo, receive, cancel } = useIncomingShareQueue();

  useIncomingShare({
    engine,
    enabled: () => engine.mobile(),
    // A notification naming a device opens its conversation: the conversation
    // is the device, because messages and files share one thread.
    onOpenChat: (deviceId) => navigate(`/devices/${encodeURIComponent(deviceId)}`),
    onShared: receive,
  });

  return (
    <ShareTargetsDialog
      files={files()}
      peers={engine.snapshot()?.peers ?? []}
      busy={busy()}
      onSend={(deviceId) => void sendTo(deviceId)}
      onClose={cancel}
    />
  );
}
