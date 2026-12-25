import { createSignal } from "solid-js";
import { Switch } from "@neut/ui/components/switch";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { copyText } from "../../lib/format";
import { Copy } from "../../lib/icons";
import { useEngine } from "../../state/engine";
import { setShowVirtualAdapters, showVirtualAdapters } from "../../state/network-filter";
import { Button, toast } from "../../ui";
import { Row, Section } from "../Section";
import { Segmented } from "./GeneralSettings";
import { interfaceReport, rebindReport, sourceKey } from "../../lib/network-report";

/**
 * The adapter filter and the read-only facts about the current listener.
 *
 * The chooser itself sits at the bottom of the device list, where an address
 * is picked while sending. What belongs to Settings is the default that keeps
 * VPN and virtual adapters out of that list, and the support text around it.
 */
export function NetworkAdapterSettings() {
  const engine = useEngine();
  const { t, locale } = useI18n();
  const network = () => engine.snapshot()!.network;
  const [saving, setSaving] = createSignal(false);

  async function chooseIpPreference(value: string) {
    if (value !== "ipv4" && value !== "ipv6") return;
    setSaving(true);
    try {
      await engine.setIpPreference(value);
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  }

  async function copyInterfaces() {
    if (await copyText(interfaceReport(network()))) {
      toast.success(t("network.copiedInterfaces"));
    } else {
      toast.error(t("common.copyFailed"));
    }
  }

  return (
    <Section
      id="connection-adapters"
      title={t("network.localNetwork")}
      description={t("network.selectionBody")}
    >
      <Row label={t("network.ipPreferenceLabel")} description={t("network.ipPreferenceBody")}>
        <div aria-busy={ariaBoolean(saving())}>
          <Segmented
            label={t("network.ipPreferenceLabel")}
            value={network().ip_preference}
            options={[
              ["ipv4", t("network.ipPreferenceIpv4")],
              ["ipv6", t("network.ipPreferenceIpv6")],
            ]}
            onSelect={(value) => void chooseIpPreference(value)}
          />
        </div>
      </Row>
      <Row label={t("network.showVirtualLabel")} description={t("network.showVirtualBody")}>
        <Switch
          checked={showVirtualAdapters()}
          aria-label={t("network.showVirtualLabel")}
          onCheckedChange={(checked) => setShowVirtualAdapters(checked)}
        />
      </Row>
      <div class="flex flex-col gap-1.5 px-4 py-2.5 text-label text-muted-foreground">
        <span>{t("network.sessionNote")}</span>
        <span>
          {t("network.currentUsage", {
            interface: network().interface ?? t("network.none"),
            address: network().local_address ?? t("network.none"),
          })}
          {" · "}
          {t(sourceKey(network().selection_source))}
        </span>
        <span>
          {t("network.listenAddr")}{" "}
          <span class="font-mono">{network().listen_addr ?? t("network.none")}</span>
          {" · "}
          {rebindReport(network(), t, locale())}
        </span>
        <span>
          {network().interface_pinned ? t("network.pinnedNote") : t("network.unpinnedNote")}
        </span>
        <span>
          <Button
            variant="outline"
            size="xs"
            icon={<Copy size={13} />}
            onClick={() => void copyInterfaces()}
          >
            {t("network.copyInterfaces")}
          </Button>
        </span>
      </div>
    </Section>
  );
}
