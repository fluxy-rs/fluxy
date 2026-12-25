import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { Section } from "../Section";
import { EnvironmentCard } from "../EnvironmentCard";
import { SettingsUpdateSection } from "../SettingsUpdateSection";
import { FirewallRules } from "./FirewallRules";
import { Troubleshooting } from "./Troubleshooting";

/**
 * What this build is, whether a newer one exists, and how to get help when it
 * will not connect.
 *
 * The firewall rules and the troubleshooting list used to be a page called
 * "Help and firewall" that the tray linked to and the rail hid behind an icon.
 * They answer "it does not work", which is the same moment you want the version
 * number, so they sit at the end of the settings list instead of behind a
 * life-buoy.
 */
export function AboutSettings() {
  const engine = useEngine();
  const { t } = useI18n();
  const settings = () => engine.snapshot()!.settings;
  const network = () => engine.snapshot()!.network;
  const transferPort = () => {
    const bound = network().listen_addr ?? "";
    const port = bound.slice(bound.lastIndexOf(":") + 1);
    return port || String(settings().listen_port || 0);
  };

  return (
    <>
      <SettingsUpdateSection />

      <Section id="about-ports" title={t("help.portsTitle")} description={t("help.portsBody")}>
        <dl class="grid grid-cols-[minmax(0,7rem)_minmax(0,1fr)] gap-x-3 gap-y-1.5 px-4 py-3 text-label">
          <dt class="text-muted-foreground">{t("help.portDiscovery")}</dt>
          <dd class="font-mono text-meta">UDP {settings().discovery_port}</dd>
          <dt class="text-muted-foreground">{t("help.portTransfer")}</dt>
          <dd class="font-mono text-meta">UDP {transferPort()}</dd>
        </dl>
        <p class="px-4 pb-3 text-label text-muted-foreground">{t("help.portNote")}</p>
        <FirewallRules discoveryPort={settings().discovery_port} transferPort={transferPort()} />
      </Section>

      <Troubleshooting discoveryPort={settings().discovery_port} />
      <EnvironmentCard />

      <p class="px-1 text-micro text-muted-foreground">{t("settings.localOnlyNote")}</p>
    </>
  );
}
