import { useI18n } from "../../i18n";
import { Copy } from "../../lib/icons";
import { Button } from "../../ui";
import { rebindReport } from "./NetworkSwitcher.utils";
import type { NetworkSwitchState } from "./useNetworkSwitch";

/** The support facts beside the choice: where it listens and what it pinned to. */
export function NetworkSwitchDetails(props: { state: NetworkSwitchState }) {
  const { t, locale } = useI18n();
  const network = () => props.state.network();

  return (
    <div class="flex flex-col gap-1.5 rounded-lg border border-border bg-muted/40 px-3 py-2 text-label text-muted-foreground">
      <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span>
          {t("network.listenAddr")}{" "}
          <span class="font-mono">{network().listen_addr ?? t("network.none")}</span>
        </span>
        <span>{rebindReport(network(), t, locale())}</span>
        <Button
          class="ml-auto"
          variant="ghost"
          size="xs"
          icon={<Copy size={13} />}
          onClick={() => void props.state.copyInterfaces()}
        >
          {t("network.copyInterfaces")}
        </Button>
      </div>
      <p>{network().interface_pinned ? t("network.pinnedNote") : t("network.unpinnedNote")}</p>
    </div>
  );
}
