import { Show, createMemo, createSignal } from "solid-js";
import { useNavigate, useParams } from "@solidjs/router";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { toast } from "../ui";
import { Workspace } from "../components/Workspace";
import { DeviceList } from "../components/DeviceWorkspace/DeviceList";
import { DeviceWorkspace } from "../components/DeviceWorkspace/DeviceWorkspace";
import { AddDeviceDialog } from "../components/AddDeviceDialog";
import { createCompact } from "../lib/viewport";

/**
 * The device section: who is here on the left, the selected device on the right.
 *
 * The selected device lives in the URL so the phone's back button returns to
 * the list, a deep link lands on a device, and a refresh keeps the pane open.
 * The tab is local state: it is a view of one device, not a place.
 */
export function DevicesPage() {
  const engine = useEngine();
  const { t } = useI18n();
  const params = useParams();
  const navigate = useNavigate();
  const compact = createCompact();
  const [addOpen, setAddOpen] = createSignal(false);

  const peers = createMemo(() => engine.snapshot()?.peers ?? []);
  const selected = createMemo(() => {
    const id = params.deviceId;
    if (!id) return undefined;
    return peers().find((peer) => peer.device_id === id);
  });

  // A device that is gone from the list cannot stay open: the counterpart is
  // either out of range or its trust was removed, and an empty pane would lie.
  const openId = createMemo(() => (selected() ? params.deviceId : undefined));

  const select = (deviceId: string) => {
    navigate(`/devices/${encodeURIComponent(deviceId)}`);
  };

  async function attach(deviceId: string) {
    const peer = peers().find((item) => item.device_id === deviceId);
    if (!peer) return;
    try {
      if (engine.snapshot()?.status.platform === "android") {
        const files = await engine.pickSourceFiles();
        if (files.length === 0) return;
        await engine.startTransfers(
          deviceId,
          files.map((file) => file.file_id),
        );
        toast.success(
          files.length === 1
            ? t("chat.attachSent", { name: files[0].name })
            : t("chat.attachSentMany", { count: files.length }),
        );
        return;
      }
      const files = await engine.pickFiles(t("chat.attachTitle"));
      if (files.length === 0) return;
      await engine.startTransfers(
        deviceId,
        files.map((file) => file.file_id),
      );
      toast.success(
        files.length === 1
          ? t("chat.attachSent", { name: files[0].name })
          : t("chat.attachSentMany", { count: files.length }),
      );
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    }
  }

  async function sendClipboard(deviceId: string) {
    try {
      await engine.shareClipboard(deviceId);
      const peer = peers().find((item) => item.device_id === deviceId);
      toast.success(t("clipboard.sentToast", { name: peer?.name ?? "" }));
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      toast.error(t("clipboard.sendFailed", { message }));
    }
  }

  return (
    <>
      <Workspace
        label={t("devices.listAria")}
        detailOpen={Boolean(openId()) && compact()}
        list={<DeviceList selectedId={openId()} onSelect={select} onAdd={() => setAddOpen(true)} />}
        detail={
          <DeviceWorkspace
            peer={selected()}
            onBack={() => navigate("/devices")}
            onAdd={() => setAddOpen(true)}
            onAttach={(deviceId) => void attach(deviceId)}
            onSendClipboard={(deviceId) => void sendClipboard(deviceId)}
          />
        }
      />

      <Show when={addOpen()}>
        <AddDeviceDialog open={addOpen()} onOpenChange={setAddOpen} />
      </Show>
    </>
  );
}
