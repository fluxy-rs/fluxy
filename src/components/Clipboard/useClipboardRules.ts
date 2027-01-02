import { createSignal, onSettled, type Accessor, type Setter } from "solid-js";
import type { ClipboardCustomRule } from "../../bindings";
import { useI18n } from "../../i18n";
import { useEngine, type EngineContextValue } from "../../state/engine";
import { toast } from "../../ui";
import type { RuleDraft, RuleEditorMode, RuleEditorState } from "./ClipboardRules.types";
import {
  draftFromRule,
  emptyRuleDraft,
  errorText,
  ruleFromDraft,
  upsertRule,
} from "./ClipboardRules.utils";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

function createRuleLoader(
  engine: EngineContextValue,
  setRules: Setter<ClipboardCustomRule[]>,
  setLoading: Setter<boolean>,
  setLoadError: Setter<string | null>,
): () => Promise<void> {
  async function load() {
    setLoading(true);
    setLoadError(null);
    try {
      setRules(await engine.clipboardRulesList());
    } catch (cause) {
      setRules([]);
      setLoadError(errorText(cause));
    } finally {
      setLoading(false);
    }
  }
  return load;
}

function createRuleEditorActions(
  engine: EngineContextValue,
  t: Translate,
  rules: Accessor<ClipboardCustomRule[]>,
  setRules: Setter<ClipboardCustomRule[]>,
  setSaving: Setter<boolean>,
  canStart: () => boolean,
) {
  const [editor, setEditor] = createSignal<RuleEditorState>(null);
  // The dialog stays mounted through its exit animation, so keep the last
  // non-null mode and draft until the next open instead of flashing the
  // add-rule defaults while closing.
  const [retained, setRetained] = createSignal<NonNullable<RuleEditorState>>({
    mode: "add",
    draft: emptyRuleDraft(),
  });
  const [editorError, setEditorError] = createSignal<string | null>(null);

  const editorDraft = () => (editor() ?? retained()).draft;
  const editorMode = (): RuleEditorMode => (editor() ?? retained()).mode;

  function showEditor(next: NonNullable<RuleEditorState>) {
    setRetained(next);
    setEditor(next);
  }

  function openAdd() {
    if (!canStart()) return;
    setEditorError(null);
    showEditor({ mode: "add", draft: emptyRuleDraft() });
  }

  function openEdit(rule: ClipboardCustomRule) {
    if (!canStart()) return;
    setEditorError(null);
    showEditor({ mode: "edit", draft: draftFromRule(rule) });
  }

  function closeEditor() {
    if (!canStart()) return;
    setEditor(null);
    setEditorError(null);
  }

  function updateDraft(patch: Partial<RuleDraft>) {
    const current = editor();
    if (!current) return;
    const next = { ...current, draft: { ...current.draft, ...patch } };
    setRetained(next);
    setEditor(next);
  }

  async function saveRule(draft: RuleDraft) {
    if (!canStart()) return;
    setSaving(true);
    setEditorError(null);
    try {
      const saved = await engine.clipboardRulesSave(upsertRule(rules(), ruleFromDraft(draft)));
      setRules(saved);
      setEditor(null);
      toast.success(t("clipboard.rulesSaved"));
    } catch (cause) {
      setEditorError(t("clipboard.rulesSaveFailed", { message: errorText(cause) }));
    } finally {
      setSaving(false);
    }
  }

  async function removeRule(id: string) {
    if (!canStart()) return;
    setSaving(true);
    try {
      const next = rules().filter((rule) => rule.id !== id);
      setRules(await engine.clipboardRulesSave(next));
      toast.success(t("clipboard.rulesDeleted"));
    } catch (cause) {
      toast.error(t("clipboard.rulesDeleteFailed", { message: errorText(cause) }));
    } finally {
      setSaving(false);
    }
  }

  async function toggleRule(rule: ClipboardCustomRule) {
    if (!canStart()) return;
    setSaving(true);
    const next = rules().map((item) =>
      item.id === rule.id ? { ...item, enabled: !item.enabled } : item,
    );
    try {
      setRules(await engine.clipboardRulesSave(next));
      toast.success(t("clipboard.rulesToggled"));
    } catch (cause) {
      toast.error(t("clipboard.rulesToggleFailed", { message: errorText(cause) }));
    } finally {
      setSaving(false);
    }
  }

  return {
    editor,
    editorDraft,
    editorMode,
    editorError,
    openAdd,
    openEdit,
    closeEditor,
    updateDraft,
    saveRule,
    removeRule,
    toggleRule,
  };
}

function createRuleTransferActions(
  engine: EngineContextValue,
  t: Translate,
  setRules: Setter<ClipboardCustomRule[]>,
  setSaving: Setter<boolean>,
  canStart: () => boolean,
) {
  const [importOpen, setImportOpen] = createSignal(false);
  const [importJson, setImportJson] = createSignal("");
  const [importError, setImportError] = createSignal<string | null>(null);
  const [exportOpen, setExportOpen] = createSignal(false);
  const [exportJson, setExportJson] = createSignal("");
  const [exportError, setExportError] = createSignal<string | null>(null);
  const [exportLoading, setExportLoading] = createSignal(false);
  const [copying, setCopying] = createSignal(false);

  async function loadExport() {
    if (exportLoading()) return;
    setExportLoading(true);
    setExportError(null);
    try {
      setExportJson(await engine.clipboardRulesExport());
    } catch (cause) {
      setExportJson("");
      setExportError(t("clipboard.rulesExportFailed", { message: errorText(cause) }));
    } finally {
      setExportLoading(false);
    }
  }

  function openImport() {
    if (!canStart()) return;
    setImportJson("");
    setImportError(null);
    setImportOpen(true);
  }

  function closeImport() {
    if (!canStart()) return;
    setImportOpen(false);
    setImportError(null);
  }

  function setImportText(value: string) {
    setImportJson(value);
  }

  async function submitImport(json: string) {
    if (!canStart()) return;
    if (!json.trim()) {
      setImportError(t("clipboard.rulesImportEmpty"));
      return;
    }
    setSaving(true);
    setImportError(null);
    try {
      const imported = await engine.clipboardRulesImport(json);
      setRules(imported);
      setImportOpen(false);
      setImportJson("");
      toast.success(t("clipboard.rulesImported", { count: imported.length }));
    } catch (cause) {
      setImportError(t("clipboard.rulesImportFailed", { message: errorText(cause) }));
    } finally {
      setSaving(false);
    }
  }

  function openExport() {
    if (!canStart() || exportLoading()) return;
    setExportOpen(true);
    setExportJson("");
    setExportError(null);
    void loadExport();
  }

  function closeExport() {
    setExportOpen(false);
    setExportError(null);
  }

  async function copyExport() {
    if (copying() || exportLoading()) return;
    const text = exportJson();
    if (!text) return;
    setCopying(true);
    try {
      // The backend owns the write so it can claim the digest and keep
      // Auto send clipboard from offering the rule JSON to peers.
      await engine.clipboardRulesCopy();
      toast.success(t("clipboard.rulesCopyDone"));
    } catch (cause) {
      toast.error(t("clipboard.rulesCopyFailed", { message: errorText(cause) }));
    } finally {
      setCopying(false);
    }
  }

  return {
    importOpen,
    importJson,
    importError,
    openImport,
    closeImport,
    setImportText,
    submitImport,
    exportOpen,
    exportJson,
    exportError,
    exportLoading,
    copying,
    openExport,
    closeExport,
    retryExport: loadExport,
    copyExport,
  };
}

/** State and actions for the custom clipboard rule list, editor and JSON transfer. */
export function useClipboardRules() {
  const engine = useEngine();
  const { t } = useI18n();
  const [rules, setRules] = createSignal<ClipboardCustomRule[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [loadError, setLoadError] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);
  const load = createRuleLoader(engine, setRules, setLoading, setLoadError);
  onSettled(() => {
    void load();
  });
  const canStart = () => !saving() && !loading() && loadError() === null;
  const editor = createRuleEditorActions(engine, t, rules, setRules, setSaving, canStart);
  const transfer = createRuleTransferActions(engine, t, setRules, setSaving, canStart);
  return { rules, loading, loadError, load, saving, ...editor, ...transfer };
}
