import { createSignal, onSettled } from "solid-js";
import type { ClipboardReportInfo } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { toast } from "../../ui";

function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

export function useClipboardReports() {
  const engine = useEngine();
  const { t } = useI18n();
  const [info, setInfo] = createSignal<ClipboardReportInfo | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [loadError, setLoadError] = createSignal<string | null>(null);
  const [opening, setOpening] = createSignal(false);
  const [clearing, setClearing] = createSignal(false);
  const [clearOpen, setClearOpen] = createSignal(false);

  async function load() {
    setLoading(true);
    setLoadError(null);
    try {
      setInfo(await engine.clipboardReportsInfo());
    } catch (cause) {
      setInfo(null);
      setLoadError(errorText(cause));
    } finally {
      setLoading(false);
    }
  }

  onSettled(() => {
    void load();
  });

  async function openFile() {
    setOpening(true);
    try {
      await engine.openClipboardReports();
    } catch (cause) {
      toast.error(t("clipboard.reportsOpenFailed", { message: errorText(cause) }));
    } finally {
      setOpening(false);
    }
  }

  async function clear() {
    if (clearing()) return;
    setClearing(true);
    try {
      setInfo(await engine.clearClipboardReports());
      setClearOpen(false);
      toast.success(t("clipboard.reportsCleared"));
    } catch (cause) {
      toast.error(t("clipboard.reportsClearFailed", { message: errorText(cause) }));
    } finally {
      setClearing(false);
    }
  }

  return {
    desktop: engine.desktop,
    info,
    loading,
    loadError,
    load,
    opening,
    openFile,
    clearing,
    clear,
    clearOpen,
    setClearOpen,
  };
}
