import { Show, createEffect, createSignal, onCleanup } from "solid-js";
import { renderSVG } from "uqr";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { pairingPayload } from "../lib/pairing";
import { copyText } from "../lib/format";
import { Button, Dialog, toast } from "../ui";

/**
 * "Show my code" - the half of pairing a desktop needs.
 *
 * Scanning is a phone action: a desktop usually has no camera and no way to aim
 * one. But the desktop is exactly the device a phone wants to scan, so this
 * component lives on both surfaces and either side can be the one being read.
 */
export function PairingQrDialog(props: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const engine = useEngine();
  const { t } = useI18n();
  const [svg, setSvg] = createSignal("");

  const renderPayload = (payload: string) => {
    if (!payload) {
      setSvg("");
      return;
    }
    try {
      // renderSVG is synchronous and returns a complete <svg> string. The
      // previous library mutated Object.prototype.toString on import and
      // crashed the whole bundle under strict mode.
      // WebKit gives an inline <svg> with only a viewBox a 0×0 layout box in
      // the dialog flex; the QR area was a white rectangle. Give the root
      // intrinsic dimensions and let the stylesheet scale it to the panel.
      setSvg(renderSVG(payload, { border: 2 }).replace("<svg ", '<svg width="320" height="320" '));
    } catch {
      setSvg("");
    }
  };

  const refresh = () => renderPayload(pairingPayload(engine.snapshot()));

  // The address follows the network, so the code is rebuilt when the dialog
  // opens and refreshed while it stays open rather than once at mount.
  createEffect(
    () => (props.open ? pairingPayload(engine.snapshot()) : null),
    (payload) => {
      if (payload !== null) renderPayload(payload);
    },
  );
  const timer = window.setInterval(() => {
    if (props.open) refresh();
  }, 4000);
  onCleanup(() => window.clearInterval(timer));

  const status = () => engine.snapshot()?.status;
  const address = () => {
    const snapshot = engine.snapshot();
    const host = snapshot?.network?.local_address ?? "";
    return host ? `${host}:${status()?.listen_port ?? 0}` : "";
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={t("pairing.myQrTitle")}
      description={t("pairing.myQrBody")}
      width="sm"
    >
      <Show
        when={svg()}
        fallback={<p class="text-xs text-muted-foreground">{t("pairing.myQrUnavailable")}</p>}
      >
        {/* A scanner needs a light field in either theme, so this is paper
            rather than a themed surface - see .qr-paper in styles.css. Writing
            it as the plain white utility instead made this app emit that
            utility into a layer that outranks the library's dark variants on
            every dialog, which is how the device sheet turned white-on-white.
            The token is deliberately not spelled out here: Tailwind scans
            comments for candidates and would re-emit it. */}
        <div class="flex justify-center rounded-lg qr-paper p-3" innerHTML={svg()} />
        {/* The caption names the address a peer would dial. An empty payload
            means there was no dialable address, so it must not print one. */}
        <p class="mt-3 text-center font-mono text-xs text-muted-foreground">
          {status()?.device_name} · {address()}
        </p>
        <Show when={status()?.identity_fingerprint}>
          {(fingerprint) => (
            <div class="rounded-lg border border-border bg-muted/30 p-3">
              <p class="text-label font-medium">{t("pairing.fingerprintLabel")}</p>
              <p class="mt-1 text-label text-muted-foreground">{t("pairing.fingerprintBody")}</p>
              <code class="mt-2 block break-all font-mono text-meta">{fingerprint()}</code>
              <Button
                class="mt-2"
                size="sm"
                variant="outline"
                onClick={async () => {
                  const copied = await copyText(fingerprint());
                  if (copied) toast.success(t("common.copied"));
                  else toast.error(t("common.copyFailed"));
                }}
              >
                {t("pairing.copyFingerprint")}
              </Button>
            </div>
          )}
        </Show>
      </Show>
    </Dialog>
  );
}
