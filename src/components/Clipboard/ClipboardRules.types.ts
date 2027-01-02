import type { ClipboardRuleMatch, ClipboardSensitivityKind } from "../../bindings";

/** Editable form shape for one rule; the backend owns the persisted shape. */
export type RuleDraft = {
  id: string;
  name: string;
  pattern: string;
  mode: ClipboardRuleMatch;
  case_sensitive: boolean;
  kind: ClipboardSensitivityKind;
  maskType: "hidden" | "keep_ends";
  head: number;
  tail: number;
  enabled: boolean;
  priority: number;
};

export type RuleEditorMode = "add" | "edit";

export type RuleEditorState = { mode: RuleEditorMode; draft: RuleDraft } | null;
