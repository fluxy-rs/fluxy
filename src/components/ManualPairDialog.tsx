import { createSignal } from "solid-js";
import { useEngine } from "../state/engine";
import { toFailure } from "../state/engine/failure";
import type { EngineFailure } from "../state/engine/types";
import { useI18n } from "../i18n";
import { Button, Dialog, Input } from "../ui";
import { Field, FieldLabel } from "@neut/ui/components/field";

/**
 * Pairing without discovery.
 *
 * The last resort for a network that filters multicast, and the only path that
 * needs the peer's fingerprint typed by hand - which is why it says where that
 * fingerprint comes from instead of leaving a 64-character box unexplained.
 */
export function ManualPairDialog(props: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const [address, setAddress] = createSignal("");
  const [fingerprint, setFingerprint] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<EngineFailure | null>(null);

  async function pair() {
    if (busy()) return;
    setBusy(true);
    setError(null);
    try {
      await engine.pairManual(address().trim(), fingerprint().trim());
      props.onOpenChange(false);
    } catch (cause) {
      setError(toFailure(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={t("mobile.manualTitle")}
      description={t("mobile.manualBody")}
      width="sm"
      footer={
        <>
          <Button variant="outline" onClick={() => props.onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="primary"
            disabled={busy() || !address().trim() || !fingerprint().trim()}
            onClick={() => void pair()}
          >
            {t("mobile.pairAction")}
          </Button>
        </>
      }
    >
      <Field>
        <FieldLabel>{t("mobile.address")}</FieldLabel>
        <Input
          value={address()}
          placeholder="192.168.1.8:49784"
          onInput={(value) => setAddress(String(value))}
        />
      </Field>
      <Field>
        <FieldLabel>{t("mobile.fingerprint")}</FieldLabel>
        <Input
          value={fingerprint()}
          placeholder="64 hex characters"
          onInput={(value) => setFingerprint(String(value))}
        />
      </Field>
      {error() ? (
        <p class="text-label text-destructive" role="alert">
          {error()!.message}
          {error()!.detail ? <span class="mt-1 block">{error()!.detail}</span> : null}
        </p>
      ) : null}
    </Dialog>
  );
}
