import { Copy, Network } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { Button } from "../../ui";
import type { NetworkSettingsState } from "./useNetworkSettings";

/** Title, the copy button, and what the runtime is currently bound to. */
export function NetworkStatusHeader(props: { state: NetworkSettingsState }) {
  const { t } = useI18n();
  const network = () => props.state.network();

  return (
    <>
      <header class="flex items-center justify-between gap-3 border-b border-border px-4 py-3">
        <div>
          <h2 id="network-settings-heading" class="text-title font-[620] tracking-[-0.012em]">
            {t("network.selectionTitle")}
          </h2>
          <p class="text-body-sm text-muted-foreground">{t("network.selectionBody")}</p>
        </div>
        <Button
          variant="outline"
          size="xs"
          onClick={() => void props.state.copyInterfaces()}
          icon={<Copy size={13} />}
        >
          {t("network.copyInterfaces")}
        </Button>
      </header>

      <div class="flex items-center gap-2 border-b border-border bg-muted/40 px-4 py-2 text-xs">
        <span
          class={`rounded-full border px-2 py-0.5 text-label ${
            props.state.isDown()
              ? "border-destructive/40 bg-destructive/10 text-destructive"
              : "border-success/40 bg-success/10 text-success"
          }`}
        >
          <Network size={13} aria-hidden="true" />
          {network().interface ?? t("network.none")}
        </span>
        <span class="px-4 py-3 text-xs text-muted-foreground">
          {network().local_address ?? t("network.none")}
          {" · "}
          {t(props.state.sourceKey(network().selection_source))}
          {" · "}
          {network().interface_pinned ? t("network.pinnedNote") : t("network.unpinnedNote")}
        </span>
      </div>
    </>
  );
}
