import { For, Show, createSignal } from "solid-js";
import { FileText, RefreshCw } from "../lib/icons";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { localizeLogTimestamp } from "../lib/format";
import { Button } from "../ui";

/// Shows the tail of the session log.
///
/// A release build has nothing attached to its stderr, so without this the only
/// way to learn why something failed on a phone is to rebuild it as a debug
/// build - which is exactly the situation this panel exists to end.
export function LogPanel() {
  const engine = useEngine();
  const { t } = useI18n();
  const [lines, setLines] = createSignal<string[] | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [failure, setFailure] = createSignal<string | null>(null);

  async function load() {
    setBusy(true);
    setFailure(null);
    try {
      setLines(await engine.appLogTail(400));
    } catch (cause) {
      setFailure(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5">
        <p class="min-w-0 flex-1 text-label text-muted-foreground">{t("settings.logHint")}</p>
        <Button
          variant="outline"
          size="sm"
          onClick={() => void load()}
          disabled={busy()}
          icon={busy() ? <RefreshCw size={14} class="animate-spin" /> : <FileText size={14} />}
        >
          {lines() === null ? t("settings.logLoad") : t("settings.logRefresh")}
        </Button>
      </div>
      <Show when={failure()}>
        <p class="border-t border-border px-4 py-2.5 text-label text-destructive" role="alert">
          {failure()}
        </p>
      </Show>
      <Show when={lines()}>
        {(entries) => (
          <Show
            when={entries().length > 0}
            fallback={
              <p class="border-t border-border px-4 py-3 text-label text-muted-foreground">
                {t("settings.logEmpty")}
              </p>
            }
          >
            <pre
              class="max-h-72 overflow-auto border-t border-border bg-muted/30 px-4 py-3 font-mono text-label leading-relaxed"
              role="group"
              aria-label={t("settings.logHeading")}
            >
              <For each={entries()}>{(line) => <div>{localizeLogTimestamp(line)}</div>}</For>
            </pre>
          </Show>
        )}
      </Show>
    </>
  );
}
