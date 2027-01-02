import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { Copy, LoaderCircle } from "../../lib/icons";
import { Button, Dialog, Textarea } from "../../ui";

export type ClipboardRulesTextDialogProps = {
  mode: "import" | "export";
  open: boolean;
  onOpenChange: (open: boolean) => void;
  value: string;
  onValueChange?: (value: string) => void;
  error: string | null;
  /** A mutation is in flight; closing and submitting are blocked. */
  busy: boolean;
  loading: boolean;
  copying: boolean;
  onImport?: (json: string) => void;
  onRetry?: () => void;
  onCopy?: () => void;
};

/** The JSON import editor and the read-only export view share one dialog shell. */
export function ClipboardRulesTextDialog(props: ClipboardRulesTextDialogProps) {
  const { t } = useI18n();
  const isImport = () => props.mode === "import";
  const title = () =>
    isImport() ? t("clipboard.rulesImportTitle") : t("clipboard.rulesExportTitle");
  const description = () =>
    isImport() ? t("clipboard.rulesImportBody") : t("clipboard.rulesExportBody");

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={title()}
      description={description()}
      width="md"
      dismissible={!props.busy}
      footer={
        isImport() ? (
          <>
            <Button
              variant="outline"
              onClick={() => props.onOpenChange(false)}
              disabled={props.busy}
            >
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              onClick={() => props.onImport?.(props.value)}
              disabled={props.busy}
            >
              {props.busy ? t("clipboard.rulesSaving") : t("clipboard.rulesImportConfirm")}
            </Button>
          </>
        ) : (
          <>
            <Show when={props.error}>
              <Button variant="outline" onClick={() => props.onRetry?.()} disabled={props.loading}>
                {t("common.retry")}
              </Button>
            </Show>
            <Button
              variant="outline"
              onClick={() => props.onCopy?.()}
              disabled={props.loading || props.copying || !props.value}
              icon={<Copy size={14} />}
            >
              {t("clipboard.rulesCopy")}
            </Button>
            <Button variant="primary" onClick={() => props.onOpenChange(false)}>
              {t("common.close")}
            </Button>
          </>
        )
      }
    >
      <Show when={props.loading}>
        <p class="flex items-center gap-2 text-label text-muted-foreground" role="status">
          <LoaderCircle size={14} class="animate-spin" aria-hidden="true" />
          {t("clipboard.rulesExportLoading")}
        </p>
      </Show>
      <Show when={props.error}>
        <p class="text-label text-destructive" role="alert">
          {props.error}
        </p>
      </Show>
      <Show when={!props.loading && (isImport() || !props.error)}>
        <Textarea
          class="min-h-48 font-mono text-micro"
          value={props.value}
          readonly={!isImport()}
          disabled={props.busy}
          rows={10}
          placeholder={isImport() ? t("clipboard.rulesImportPlaceholder") : undefined}
          aria-label={title()}
          onValueChange={(value) => props.onValueChange?.(value)}
        />
      </Show>
    </Dialog>
  );
}
