import type { ClipboardRuleMatch, ClipboardSensitivityKind } from "../../bindings";
import type { RuleDraft } from "./ClipboardRules.types";

/** Default keep-ends values when a rule switches from hidden to keep ends. */
export const KEEP_ENDS_DEFAULT = 2;

export const RULE_MODES: ClipboardRuleMatch[] = ["regex", "keyword"];

export const RULE_KINDS: ClipboardSensitivityKind[] = [
  "password",
  "api_key",
  "private_key",
  "jwt",
  "otp",
  "bank_card",
  "national_id",
  "credential_url",
  "secret_assignment",
  "custom",
  "other",
  "iban",
  "high_entropy",
];

const KIND_KEYS: Record<ClipboardSensitivityKind, string> = {
  password: "clipboard.sensitivityKind.password",
  api_key: "clipboard.sensitivityKind.apiKey",
  private_key: "clipboard.sensitivityKind.privateKey",
  jwt: "clipboard.sensitivityKind.jwt",
  otp: "clipboard.sensitivityKind.otp",
  bank_card: "clipboard.sensitivityKind.bankCard",
  national_id: "clipboard.sensitivityKind.nationalId",
  credential_url: "clipboard.sensitivityKind.credentialUrl",
  secret_assignment: "clipboard.sensitivityKind.secretAssignment",
  custom: "clipboard.sensitivityKind.custom",
  other: "clipboard.sensitivityKind.other",
  iban: "clipboard.sensitivityKind.iban",
  high_entropy: "clipboard.sensitivityKind.highEntropy",
};

const MODE_KEYS: Record<ClipboardRuleMatch, string> = {
  regex: "clipboard.rulesModeRegex",
  keyword: "clipboard.rulesModeKeyword",
};

export function sensitivityKindKey(kind: ClipboardSensitivityKind): string {
  return KIND_KEYS[kind];
}

export function ruleModeKey(mode: ClipboardRuleMatch): string {
  return MODE_KEYS[mode];
}

export const EMPTY_RULE_DRAFT: RuleDraft = {
  id: "",
  name: "",
  pattern: "",
  mode: "regex",
  case_sensitive: false,
  kind: "custom",
  maskType: "hidden",
  head: KEEP_ENDS_DEFAULT,
  tail: KEEP_ENDS_DEFAULT,
  enabled: true,
  priority: 0,
};
