import { Copy, Network } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { Button } from "../../ui";
import type { NetworkDiagnosticsState } from "./useNetworkDiagnostics";

/** Title, the copy button, and the pill that names the current state. */
export function NetworkDiagnosticsHeader(props: { state: NetworkDiagnosticsState }) {
  const { t } = useI18n();

  return (
    <>
      <header class="flex items-center justify-between gap-3 border-b border-border px-4 py-3">
        <div>
          <h2 id="network-heading" class="text-title font-[620] tracking-[-0.012em]">
            {t("network.title")}
          </h2>
          <p class="text-body-sm text-muted-foreground">{t("network.body")}</p>
        </div>
        <Button
          variant="outline"
          size="xs"
          onClick={() => void props.state.copyDiagnostics()}
          icon={<Copy size={13} />}
        >
          {t("settings.copyDiagnostics")}
        </Button>
      </header>

      <div class="flex items-center gap-2 border-b border-border bg-muted/40 px-4 py-2 text-xs">
        <span class={props.state.toneClass(props.state.tone())}>
          <Network size={13} aria-hidden="true" />
          {t(props.state.statusKey())}
        </span>
        <span class="px-4 py-3 text-xs text-muted-foreground">{props.state.network().detail}</span>
      </div>
    </>
  );
}
