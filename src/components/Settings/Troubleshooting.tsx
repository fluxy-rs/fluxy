import { For } from "solid-js";
import { useI18n } from "../../i18n";
import { Section } from "../Section";

const PROBLEMS: Array<[string, string]> = [
  ["help.troubleMdns", "help.troubleMdnsBody"],
  ["help.troubleFirewall", "help.troubleFirewallBody"],
  ["help.troublePublic", "help.troublePublicBody"],
  ["help.troubleVpn", "help.troubleVpnBody"],
  ["help.troubleHotspot", "help.troubleHotspotBody"],
];

/**
 * The five reasons two machines cannot see each other, in the order they are
 * worth checking. Each one names something the reader can go and look at.
 */
export function Troubleshooting(props: { discoveryPort: number }) {
  const { t } = useI18n();
  return (
    <Section id="about-trouble" title={t("help.troubleTitle")} description={t("help.troubleBody")}>
      <dl class="flex flex-col gap-2.5 px-4 py-3">
        <For each={PROBLEMS}>
          {([question, answer]) => (
            <div class="flex flex-col gap-0.5">
              <dt class="text-body-sm font-medium">{t(question)}</dt>
              <dd class="text-label text-muted-foreground">
                {t(answer, { discovery: props.discoveryPort })}
              </dd>
            </div>
          )}
        </For>
      </dl>
    </Section>
  );
}
