import { createSignal } from "solid-js";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { Button, toast } from "../ui";
import { LoaderCircle, ScanLine } from "../lib/icons";
import { parsePairingPayload } from "../lib/pairing";

/**
 * Pair by pointing the camera at the other screen.
 *
 * The code only says where a device is and which key to pin; both screens still
 * compare a six-digit SAS afterwards, so a photographed code cannot establish
 * trust on its own. Android is the only platform with the plugin, which is why
 * the caller decides whether to offer this at all.
 */
export function ScanButton() {
  const engine = useEngine();
  const { t } = useI18n();
  const [busy, setBusy] = createSignal(false);

  async function scan() {
    if (busy()) return;
    setBusy(true);
    try {
      const scanner = await import("@tauri-apps/plugin-barcode-scanner");
      if ((await scanner.checkPermissions()) !== "granted") {
        const state = await scanner.requestPermissions();
        if (state !== "granted") {
          toast.error(t("mobile.scanNoPermission"));
          return;
        }
      }
      const result = await scanner.scan({});
      const payload = parsePairingPayload(result.content);
      if (!payload) {
        toast.error(t("mobile.scanNotOurs"));
        return;
      }
      // The parser guarantees an address and a usable port: a code without one
      // is rejected as "not ours" before this point.
      await engine.pairManual(`${payload.addr}:${payload.port}`, payload.fp);
    } catch (cause) {
      // The plugin rejects with a plain object, so String(cause) prints
      // [object Object] and hides the reason.
      const detail = cause as { message?: string; code?: string } | null;
      const message = detail?.message ?? detail?.code ?? JSON.stringify(cause);
      if (!message.toLowerCase().includes("cancel")) {
        toast.error(t("mobile.scanFailed", { message }));
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <Button
      size="sm"
      disabled={busy()}
      onClick={() => void scan()}
      icon={busy() ? <LoaderCircle size={14} class="animate-spin" /> : <ScanLine size={14} />}
    >
      {t("mobile.scanAction")}
    </Button>
  );
}
