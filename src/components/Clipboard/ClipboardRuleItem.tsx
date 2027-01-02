import { Switch } from "@neut/ui/components/switch";
import type { ClipboardCustomRule } from "../../bindings";
import { useI18n } from "../../i18n";
import { TextCursorInput, Trash } from "../../lib/icons";
import { Button } from "../../ui";
import { ruleModeKey, sensitivityKindKey } from "./ClipboardRules.consts";

export type ClipboardRuleItemProps = {
  rule: ClipboardCustomRule;
  disabled: boolean;
  onToggle: (rule: ClipboardCustomRule) => void;
  onEdit: (rule: ClipboardCustomRule) => void;
  onDelete: (id: string) => void;
};

/** One saved rule: its state, what it matches and how it marks a match. */
export function ClipboardRuleItem(props: ClipboardRuleItemProps) {
  const { t } = useI18n();
  const name = () => props.rule.name.trim() || t("clipboard.rulesUnnamed");
  const maskSummary = () =>
    props.rule.mask.type === "hidden"
      ? t("clipboard.rulesMaskHidden")
      : t("clipboard.rulesMaskKeepEndsSummary", {
          head: props.rule.mask.head,
          tail: props.rule.mask.tail,
        });

  return (
    <li class="flex items-start gap-3 rounded-lg border border-border bg-muted/30 p-3">
      <Switch
        checked={props.rule.enabled}
        disabled={props.disabled}
        aria-label={t("clipboard.rulesToggleAria", { name: name() })}
        onCheckedChange={() => props.onToggle(props.rule)}
      />
      <div class="flex min-w-0 flex-1 flex-col gap-1.5">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <span class="min-w-0 break-words text-body font-medium">{name()}</span>
          <div class="flex shrink-0 items-center gap-1.5">
            <Button
              size="xs"
              variant="outline"
              aria-label={t("clipboard.rulesEditAria", { name: name() })}
              disabled={props.disabled}
              onClick={() => props.onEdit(props.rule)}
              icon={<TextCursorInput size={13} />}
            >
              {t("clipboard.rulesEdit")}
            </Button>
            <Button
              size="xs"
              variant="destructive"
              aria-label={t("clipboard.rulesDeleteAria", { name: name() })}
              disabled={props.disabled}
              onClick={() => props.onDelete(props.rule.id)}
              icon={<Trash size={13} />}
            >
              {t("clipboard.rulesDelete")}
            </Button>
          </div>
        </div>
        <code class="block break-all rounded-md bg-muted px-2 py-1 font-mono text-micro text-muted-foreground">
          {props.rule.pattern}
        </code>
        <div class="flex flex-wrap items-center gap-1.5">
          <span class="rounded-full bg-muted px-1.5 py-0.5 text-micro text-muted-foreground">
            {t(sensitivityKindKey(props.rule.kind))}
          </span>
          <span class="rounded-full bg-muted px-1.5 py-0.5 text-micro text-muted-foreground">
            {t(ruleModeKey(props.rule.mode))}
          </span>
          <span class="rounded-full bg-muted px-1.5 py-0.5 text-micro text-muted-foreground">
            {maskSummary()}
          </span>
          <span class="rounded-full bg-muted px-1.5 py-0.5 text-micro text-muted-foreground">
            {t("clipboard.rulesPriorityValue", { priority: props.rule.priority })}
          </span>
        </div>
      </div>
    </li>
  );
}
