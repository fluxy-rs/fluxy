import { For, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { Field, FieldDescription, FieldLabel } from "@neut/ui/components/field";
import { Switch } from "@neut/ui/components/switch";
import { useI18n } from "../../i18n";
import { Button, Dialog, Input, Textarea } from "../../ui";
import { RULE_KINDS, RULE_MODES, ruleModeKey, sensitivityKindKey } from "./ClipboardRules.consts";
import type { RuleDraft } from "./ClipboardRules.types";
import { wholeNumber } from "./ClipboardRules.utils";

export type ClipboardRuleEditorProps = {
  open: boolean;
  mode: "add" | "edit";
  draft: RuleDraft;
  error: string | null;
  saving: boolean;
  onChange: (patch: Partial<RuleDraft>) => void;
  onSave: (draft: RuleDraft) => void;
  onCancel: () => void;
};

type FieldChange = (patch: Partial<RuleDraft>) => void;

function SelectField(props: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children: JSX.Element;
}) {
  return (
    <label class="flex flex-col gap-1">
      <span class="text-label text-muted-foreground">{props.label}</span>
      <select
        class="h-8 w-full min-w-0 rounded-lg border border-input bg-transparent px-2.5 py-1 text-base transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
        value={props.value}
        onChange={(event) => props.onChange(event.currentTarget.value)}
      >
        {props.children}
      </select>
    </label>
  );
}

function NumberField(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  hint?: string;
  onChange: (value: number) => void;
}) {
  return (
    <Field>
      <FieldLabel>{props.label}</FieldLabel>
      <Input
        type="number"
        min={props.min}
        max={props.max}
        value={props.value}
        onInput={(value) => props.onChange(wholeNumber(Number(value)))}
      />
      <Show when={props.hint}>
        <FieldDescription>{props.hint}</FieldDescription>
      </Show>
    </Field>
  );
}

function ToggleRow(props: {
  label: string;
  description?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div class="flex items-start justify-between gap-3">
      <div class="flex min-w-0 flex-col gap-0.5">
        <span class="text-body font-medium">{props.label}</span>
        <Show when={props.description}>
          <span class="text-label text-muted-foreground">{props.description}</span>
        </Show>
      </div>
      <Switch
        checked={props.checked}
        disabled={props.disabled}
        aria-label={props.label}
        onCheckedChange={props.onChange}
      />
    </div>
  );
}

function RuleFields(props: { draft: RuleDraft; saving: boolean; onChange: FieldChange }) {
  const { t } = useI18n();
  const keyword = () => props.draft.mode === "keyword";
  const keepEnds = () => props.draft.maskType === "keep_ends";
  return (
    <fieldset disabled={props.saving} class="flex min-w-0 flex-col gap-3">
      <Field>
        <FieldLabel>{t("clipboard.rulesName")}</FieldLabel>
        <Input
          value={props.draft.name}
          placeholder={t("clipboard.rulesNamePlaceholder")}
          onInput={(value) => props.onChange({ name: String(value) })}
        />
      </Field>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <SelectField
          label={t("clipboard.rulesMode")}
          value={props.draft.mode}
          onChange={(mode) => {
            const next = mode as RuleDraft["mode"];
            // Case sensitivity only exists for keyword rules; a regex carries
            // its own inline flags, so clear the stale checkbox value.
            props.onChange(
              next === "keyword" ? { mode: next } : { mode: next, case_sensitive: false },
            );
          }}
        >
          <For each={RULE_MODES}>
            {(mode) => <option value={mode}>{t(ruleModeKey(mode))}</option>}
          </For>
        </SelectField>
        <SelectField
          label={t("clipboard.rulesKind")}
          value={props.draft.kind}
          onChange={(kind) => props.onChange({ kind: kind as RuleDraft["kind"] })}
        >
          <For each={RULE_KINDS}>
            {(kind) => <option value={kind}>{t(sensitivityKindKey(kind))}</option>}
          </For>
        </SelectField>
      </div>
      <Field>
        <FieldLabel>{t("clipboard.rulesPattern")}</FieldLabel>
        <Textarea
          class="min-h-16 font-mono text-micro"
          value={props.draft.pattern}
          placeholder={
            keyword()
              ? t("clipboard.rulesPatternPlaceholderKeyword")
              : t("clipboard.rulesPatternPlaceholderRegex")
          }
          rows={2}
          onValueChange={(value) => props.onChange({ pattern: value })}
        />
        <FieldDescription>
          {keyword()
            ? t("clipboard.rulesPatternKeywordHint")
            : t("clipboard.rulesPatternRegexHint")}
        </FieldDescription>
      </Field>
      <ToggleRow
        label={t("clipboard.rulesCaseSensitive")}
        description={t("clipboard.rulesCaseSensitiveHint")}
        checked={keyword() && props.draft.case_sensitive}
        disabled={props.saving || !keyword()}
        onChange={(checked) => props.onChange({ case_sensitive: checked })}
      />
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <SelectField
          label={t("clipboard.rulesMask")}
          value={props.draft.maskType}
          onChange={(maskType) => props.onChange({ maskType: maskType as RuleDraft["maskType"] })}
        >
          <option value="hidden">{t("clipboard.rulesMaskHidden")}</option>
          <option value="keep_ends">{t("clipboard.rulesMaskKeepEnds")}</option>
        </SelectField>
        <Show when={keepEnds()}>
          <NumberField
            label={t("clipboard.rulesHead")}
            value={props.draft.head}
            min={0}
            max={8}
            onChange={(head) => props.onChange({ head })}
          />
          <NumberField
            label={t("clipboard.rulesTail")}
            value={props.draft.tail}
            min={0}
            max={8}
            onChange={(tail) => props.onChange({ tail })}
          />
        </Show>
      </div>
      <Show when={keepEnds()}>
        <p class="text-label text-muted-foreground">{t("clipboard.rulesHeadTailHint")}</p>
      </Show>
      <NumberField
        label={t("clipboard.rulesPriority")}
        value={props.draft.priority}
        min={-100}
        max={100}
        hint={t("clipboard.rulesPriorityHint")}
        onChange={(priority) => props.onChange({ priority })}
      />
      <ToggleRow
        label={t("clipboard.rulesEnabled")}
        checked={props.draft.enabled}
        disabled={props.saving}
        onChange={(enabled) => props.onChange({ enabled })}
      />
    </fieldset>
  );
}

/** Add or edit one rule. All values stay in the hook; validation errors come back inline. */
export function ClipboardRuleEditor(props: ClipboardRuleEditorProps) {
  const { t } = useI18n();
  return (
    <Dialog
      open={props.open}
      onOpenChange={(open) => {
        if (!open) props.onCancel();
      }}
      title={props.mode === "add" ? t("clipboard.rulesAddTitle") : t("clipboard.rulesEditTitle")}
      description={t("clipboard.rulesEditorBody")}
      width="md"
      dismissible={!props.saving}
      footer={
        <>
          <Button variant="outline" onClick={() => props.onCancel()} disabled={props.saving}>
            {t("common.cancel")}
          </Button>
          <Button
            variant="primary"
            onClick={() => props.onSave(props.draft)}
            disabled={props.saving}
          >
            {props.saving ? t("clipboard.rulesSaving") : t("clipboard.rulesSave")}
          </Button>
        </>
      }
    >
      <Show when={props.error}>
        <p class="text-label text-destructive" role="alert">
          {props.error}
        </p>
      </Show>
      <RuleFields draft={props.draft} saving={props.saving} onChange={props.onChange} />
    </Dialog>
  );
}
