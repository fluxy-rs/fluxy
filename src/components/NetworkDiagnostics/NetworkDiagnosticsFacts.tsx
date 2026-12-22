import { For, Show } from "solid-js";

import { useI18n } from "../../i18n";
import type { NetworkDiagnosticsState } from "./useNetworkDiagnostics";

/** Every fact the panel reports, including the gateway fallback counters. */
export function NetworkDiagnosticsFacts(props: { state: NetworkDiagnosticsState }) {
  const { t } = useI18n();
  const network = () => props.state.network();

  return (
    <>
      <dl class="grid grid-cols-[10rem_minmax(0,1fr)] gap-x-4 gap-y-2 px-4 py-3 text-sm">
        <div>
          <dt>{t("network.interface")}</dt>
          <dd>{network().interface ?? t("network.none")}</dd>
        </div>
        <div>
          <dt>{t("network.localAddress")}</dt>
          <dd class="font-mono text-xs">{network().local_address ?? t("network.none")}</dd>
        </div>
        <div>
          <dt>{t("network.listenAddr")}</dt>
          <dd class="font-mono text-xs">{network().listen_addr ?? t("network.none")}</dd>
        </div>
        <div>
          <dt>{t("network.service")}</dt>
          <dd class="font-mono text-xs">{network().mdns_service}</dd>
        </div>
        <div>
          <dt>{t("network.advertised")}</dt>
          <dd>
            {network().advertised ? t("common.yes") : t("common.no")}
            {" · "}
            {network().browsing ? t("network.browsing") : t("network.notBrowsing")}
          </dd>
        </div>
        <div>
          <dt>{t("network.nearby")}</dt>
          <dd class="font-mono text-xs">{network().nearby_count}</dd>
        </div>
        <div>
          <dt>{t("network.fallback")}</dt>
          <dd>
            {network().fallback_active
              ? t("network.fallbackActive")
              : t("network.fallbackInactive")}
            {" · "}
            {t("network.fallbackStats", {
              probes: network().fallback_probes_sent,
              replies: network().fallback_responses,
            })}
          </dd>
        </div>
        <Show when={network().fallback_gateway}>
          <div>
            <dt>{t("network.fallbackGateway")}</dt>
            <dd class="font-mono text-xs">{network().fallback_gateway}</dd>
          </div>
        </Show>
        <Show when={network().fallback_peers > 0}>
          <div>
            <dt>{t("network.fallbackPeers")}</dt>
            <dd class="font-mono text-xs">{network().fallback_peers}</dd>
          </div>
        </Show>
        <Show when={network().fallback_targets.length > 0}>
          <div class="col-span-2 flex flex-col gap-1">
            <dt>{t("network.fallbackTargets")}</dt>
            <dd class="flex flex-col gap-0.5 font-mono text-xs">
              <For each={network().fallback_targets}>
                {(target) => <span class="font-mono text-xs">{target}</span>}
              </For>
            </dd>
          </div>
        </Show>
        <div class="col-span-2 flex flex-col gap-1">
          <dt>{t("network.interfaces")}</dt>
          <dd class="flex flex-col gap-0.5 font-mono text-xs">
            <Show
              when={network().local_addresses.length > 0}
              fallback={<span class="text-xs text-muted-foreground">{t("network.none")}</span>}
            >
              <For each={network().local_addresses}>
                {(address) => <span class="font-mono text-xs">{address}</span>}
              </For>
            </Show>
          </dd>
        </div>
      </dl>
      <Show when={network().fallback_last_error}>
        <p class="px-4 py-3 text-xs text-muted-foreground">
          {t("network.fallbackError", { message: network().fallback_last_error ?? "" })}
        </p>
      </Show>
      <p class="px-4 py-3 text-xs text-muted-foreground">{t("network.note")}</p>
    </>
  );
}
