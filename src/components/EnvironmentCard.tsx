import { For, createMemo, createSignal, onCleanup } from "solid-js";
import { Button, toast } from "../ui";
import { useI18n } from "../i18n";
import { useEngine } from "../state/engine";
import { copyText as writeClipboard } from "../lib/format";
import { Section } from "./Section";

/**
 * What this machine is running.
 *
 * Added after a car head unit showed the app with no styles at all and there
 * was no debugger to ask: the answer is almost always the WebView version, and
 * the only way to get it out of such a device is to print it on screen. The
 * probes say which CSS the engine understands, which is what decides whether a
 * bundle renders or falls apart.
 */
export function EnvironmentCard() {
  const engine = useEngine();
  const { t } = useI18n();
  const [copied, setCopied] = createSignal(false);
  let copiedTimer: number | undefined;
  onCleanup(() => window.clearTimeout(copiedTimer));

  const supports = (feature: string) => (CSS.supports(feature) ? "✓" : "✗");

  /// Cascade layers cannot be asked about with CSS.supports - the first version
  /// here tested `(color: red)` and reported a cheerful tick on an engine that
  /// drops every layer. A one-rule sheet is the only honest probe.
  const supportsLayers = createMemo(() => {
    const style = document.createElement("style");
    style.textContent = "@layer fx-probe{.fx-probe{color:rgb(1,2,3)}}";
    document.head.append(style);
    const probe = document.createElement("div");
    probe.className = "fx-probe";
    document.body.append(probe);
    const layered = getComputedStyle(probe).color === "rgb(1, 2, 3)";
    probe.remove();
    style.remove();
    return layered;
  });

  const rows = createMemo(() => [
    { label: t("help.envVersion"), value: engine.snapshot()?.status.version ?? "?" },
    // Which build, not just which version: every APK carries the same semver.
    { label: t("help.envBuild"), value: __BUILD_ID__ },
    { label: t("help.envPlatform"), value: navigator.platform || "?" },
    { label: t("help.envAgent"), value: navigator.userAgent },
    { label: t("help.envLayers"), value: `${supportsLayers() ? "✓" : "✗"} @layer` },
    { label: t("help.envColors"), value: `${supports("color: oklch(0.5 0.1 200)")} oklch` },
    {
      label: t("help.envMix"),
      value: `${supports("color: color-mix(in srgb, red, blue)")} color-mix`,
    },
    {
      label: t("help.envViewport"),
      value: `${window.innerWidth}×${window.innerHeight} @${window.devicePixelRatio}`,
    },
  ]);

  const report = () =>
    rows()
      .map((row) => `${row.label}: ${row.value}`)
      .join("\n");

  async function copy() {
    if (await writeClipboard(report())) {
      setCopied(true);
      window.clearTimeout(copiedTimer);
      copiedTimer = window.setTimeout(() => setCopied(false), 2000);
      toast.success(t("help.envCopied"));
      return;
    }
    toast.error(t("chat.copyFailed"));
  }

  return (
    <Section
      id="about-environment"
      title={t("help.envTitle")}
      description={t("help.envBody")}
      aside={
        <Button size="sm" variant="outline" onClick={() => void copy()}>
          {copied() ? t("help.envCopied") : t("help.envCopy")}
        </Button>
      }
    >
      <dl class="grid grid-cols-[9rem_minmax(0,1fr)] gap-x-3 gap-y-1.5 px-4 py-3 text-label">
        <For each={rows()}>
          {(row) => (
            <>
              <dt class="text-muted-foreground">{row.label}</dt>
              <dd class="break-all font-mono text-meta">{row.value}</dd>
            </>
          )}
        </For>
      </dl>
    </Section>
  );
}
