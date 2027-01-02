import { For, Show } from "solid-js";
import { useI18n } from "../../i18n";
import { Download, LoaderCircle, Plus, RefreshCw, Upload } from "../../lib/icons";
import { Button } from "../../ui";
import { Row } from "../Section";
import { ClipboardRuleEditor } from "./ClipboardRuleEditor";
import { ClipboardRuleItem } from "./ClipboardRuleItem";
import { ClipboardRulesTextDialog } from "./ClipboardRulesTextDialog";
import { useClipboardRules } from "./useClipboardRules";

type ClipboardRulesState = ReturnType<typeof useClipboardRules>;

/** The editor and the two JSON dialogs share the hook state but keep the list row short. */
function RuleDialogs(props: { rules: ClipboardRulesState }) {
  return (
    <>
      <ClipboardRuleEditor
        open={props.rules.editor() !== null}
        mode={props.rules.editorMode()}
        draft={props.rules.editorDraft()}
        error={props.rules.editorError()}
        saving={props.rules.saving()}
        onChange={(patch) => props.rules.updateDraft(patch)}
        onSave={(draft) => void props.rules.saveRule(draft)}
        onCancel={() => props.rules.closeEditor()}
      />
      <ClipboardRulesTextDialog
        mode="import"
        open={props.rules.importOpen()}
        onOpenChange={(open) => {
          if (!open) props.rules.closeImport();
        }}
        value={props.rules.importJson()}
        onValueChange={(value) => props.rules.setImportText(value)}
        error={props.rules.importError()}
        busy={props.rules.saving()}
        loading={false}
        copying={false}
        onImport={(json) => void props.rules.submitImport(json)}
      />
      <ClipboardRulesTextDialog
        mode="export"
        open={props.rules.exportOpen()}
        onOpenChange={(open) => {
          if (!open) props.rules.closeExport();
        }}
        value={props.rules.exportJson()}
        error={props.rules.exportError()}
        busy={false}
        loading={props.rules.exportLoading()}
        copying={props.rules.copying()}
        onRetry={() => void props.rules.retryExport()}
        onCopy={() => void props.rules.copyExport()}
      />
    </>
  );
}

/** User-defined clipboard rules: list, add/edit dialog, import and export. */
export function ClipboardRules() {
  const { t } = useI18n();
  const rules = useClipboardRules();
  const actionsDisabled = () =>
    rules.loading() || rules.saving() || rules.exportLoading() || rules.loadError() !== null;

  return (
    <>
      <Row stacked label={t("clipboard.rulesLabel")} description={t("clipboard.rulesBody")}>
        <div class="flex flex-col gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <Show when={!rules.loading() && !rules.loadError()}>
              <span class="text-label text-muted-foreground">
                {t("clipboard.rulesCount", { count: rules.rules().length })}
              </span>
            </Show>
            <div class="ml-auto flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="primary"
                disabled={actionsDisabled()}
                onClick={() => rules.openAdd()}
                icon={<Plus size={14} />}
              >
                {t("clipboard.rulesAdd")}
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={actionsDisabled()}
                onClick={() => rules.openImport()}
                icon={<Upload size={14} />}
              >
                {t("clipboard.rulesImport")}
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={actionsDisabled()}
                onClick={() => rules.openExport()}
                icon={<Download size={14} />}
              >
                {t("clipboard.rulesExport")}
              </Button>
            </div>
          </div>
          <Show when={rules.loading()}>
            <p class="flex items-center gap-2 text-label text-muted-foreground" role="status">
              <LoaderCircle size={14} class="animate-spin" aria-hidden="true" />
              {t("clipboard.rulesLoading")}
            </p>
          </Show>
          <Show when={!rules.loading() && rules.loadError()}>
            {(message) => (
              <div class="flex flex-wrap items-center justify-between gap-2">
                <p class="text-label text-destructive" role="alert">
                  {t("clipboard.rulesLoadFailed", { message: message() })}
                </p>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void rules.load()}
                  icon={<RefreshCw size={14} />}
                >
                  {t("common.retry")}
                </Button>
              </div>
            )}
          </Show>
          <Show when={!rules.loading() && !rules.loadError()}>
            <Show
              when={rules.rules().length === 0}
              fallback={
                <ul class="flex flex-col gap-2">
                  <For each={rules.rules()}>
                    {(rule) => (
                      <ClipboardRuleItem
                        rule={rule}
                        disabled={rules.saving()}
                        onToggle={(item) => void rules.toggleRule(item)}
                        onEdit={(item) => rules.openEdit(item)}
                        onDelete={(id) => void rules.removeRule(id)}
                      />
                    )}
                  </For>
                </ul>
              }
            >
              <p class="text-label text-muted-foreground">{t("clipboard.rulesEmpty")}</p>
            </Show>
          </Show>
        </div>
      </Row>
      <RuleDialogs rules={rules} />
    </>
  );
}
