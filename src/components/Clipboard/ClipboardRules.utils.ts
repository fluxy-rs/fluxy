import type { ClipboardCustomRule, ClipboardRuleMask } from "../../bindings";
import { EMPTY_RULE_DRAFT, KEEP_ENDS_DEFAULT } from "./ClipboardRules.consts";
import type { RuleDraft } from "./ClipboardRules.types";

export function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

export function emptyRuleDraft(): RuleDraft {
  return { ...EMPTY_RULE_DRAFT };
}

/** Turn a saved rule into editable fields, keeping a valid default for keep ends. */
export function draftFromRule(rule: ClipboardCustomRule): RuleDraft {
  const mask = rule.mask;
  return {
    id: rule.id,
    name: rule.name,
    pattern: rule.pattern,
    mode: rule.mode,
    case_sensitive: rule.case_sensitive,
    kind: rule.kind,
    maskType: mask.type,
    head: mask.type === "keep_ends" ? mask.head : KEEP_ENDS_DEFAULT,
    tail: mask.type === "keep_ends" ? mask.tail : KEEP_ENDS_DEFAULT,
    enabled: rule.enabled,
    priority: rule.priority,
  };
}

/** Empty or non-finite number fields fall back to 0; the backend validates ranges. */
export function wholeNumber(value: number): number {
  return Number.isFinite(value) ? Math.trunc(value) : 0;
}

export function ruleFromDraft(draft: RuleDraft): ClipboardCustomRule {
  const mask: ClipboardRuleMask =
    draft.maskType === "hidden"
      ? { type: "hidden" }
      : { type: "keep_ends", head: wholeNumber(draft.head), tail: wholeNumber(draft.tail) };
  return {
    id: draft.id,
    name: draft.name,
    pattern: draft.pattern,
    mode: draft.mode,
    case_sensitive: draft.case_sensitive,
    kind: draft.kind,
    mask,
    enabled: draft.enabled,
    priority: wholeNumber(draft.priority),
  };
}

/** Replace a rule by id, or append it when the id is new. */
export function upsertRule(
  rules: ClipboardCustomRule[],
  rule: ClipboardCustomRule,
): ClipboardCustomRule[] {
  const index = rules.findIndex((item) => item.id !== "" && item.id === rule.id);
  if (index < 0) return [...rules, rule];
  return rules.map((item, at) => (at === index ? rule : item));
}
