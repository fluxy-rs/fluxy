import { Show, createSignal } from "solid-js";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { Button, Dialog } from "../ui";
import { PairingQrDialog } from "./PairingQrDialog";
import { ManualPairDialog } from "./ManualPairDialog";
import { ScanButton } from "./ScanButton";
import { AddMethod } from "./AddMethod";
import { Keyboard, QrCode, ScanLine } from "../lib/icons";

/**
 * The ways another machine can reach this one.
 *
 * They used to be scattered: a QR icon in the rail, a manual-address dialog that
 * only existed on the phone page, and a scan button reachable only from
 * Android. Someone who has just installed Fluxy on two machines has one
 * question - "how do I add the other one" - so all three answers are here, in
 * the order that costs the least effort.
 */
export function AddDeviceDialog(props: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const [qrOpen, setQrOpen] = createSignal(false);
  const [manualOpen, setManualOpen] = createSignal(false);
  const android = () => engine.snapshot()?.status.platform === "android";

  return (
    <>
      <Dialog
        open={props.open}
        onOpenChange={props.onOpenChange}
        title={t("devices.addTitle")}
        description={t("devices.addBody")}
        width="md"
      >
        <div class="flex flex-col gap-2">
          <Show when={android()}>
            <AddMethod
              icon={<ScanLine size={18} aria-hidden="true" />}
              title={t("devices.addScanTitle")}
              body={t("devices.addScanBody")}
              action={<ScanButton />}
            />
          </Show>
          <AddMethod
            icon={<QrCode size={18} aria-hidden="true" />}
            title={t("devices.addCodeTitle")}
            body={t("devices.addCodeBody")}
            action={
              <Button
                size="sm"
                variant="outline"
                onClick={() => setQrOpen(true)}
                icon={<QrCode size={14} />}
              >
                {t("devices.addCodeAction")}
              </Button>
            }
          />
          <AddMethod
            icon={<Keyboard size={18} aria-hidden="true" />}
            title={t("devices.addManualTitle")}
            body={t("devices.addManualBody")}
            action={
              <Button
                size="sm"
                variant="outline"
                onClick={() => setManualOpen(true)}
                icon={<Keyboard size={14} />}
              >
                {t("mobile.manualOpen")}
              </Button>
            }
          />
        </div>
        <p class="text-meta text-muted-foreground">{t("devices.addNote")}</p>
      </Dialog>

      <Show when={qrOpen()}>
        <PairingQrDialog open={qrOpen()} onOpenChange={setQrOpen} />
      </Show>
      <ManualPairDialog open={manualOpen()} onOpenChange={setManualOpen} />
    </>
  );
}
