import { Show } from "solid-js";
import { useI18n } from "../../i18n";
import { FolderOpen, LoaderCircle, RefreshCw, Trash } from "../../lib/icons";
import { Button, Dialog } from "../../ui";
import { Row } from "../Section";
import { useClipboardReports } from "./useClipboardReports";

/**
 * The local false-positive report file: where it is, how many entries it has,
 * and the two user-controlled actions on it. Nothing here ever uploads it;
 * the warning says to review it before attaching it to an issue.
 */
export function ClipboardReports() {
  const { t } = useI18n();
  const reports = useClipboardReports();

  return (
    <>
      <Row stacked label={t("clipboard.reportsLabel")} description={t("clipboard.reportsWarning")}>
        <div class="flex flex-col gap-2">
          <Show when={reports.loading()}>
            <p class="flex items-center gap-2 text-label text-muted-foreground" role="status">
              <LoaderCircle size={14} class="animate-spin" aria-hidden="true" />
              {t("clipboard.reportsLoading")}
            </p>
          </Show>
          <Show when={!reports.loading() && reports.loadError()}>
            {(message) => (
              <div class="flex flex-wrap items-center justify-between gap-2">
                <p class="text-label text-destructive" role="alert">
                  {t("clipboard.reportsLoadFailed", { message: message() })}
                </p>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void reports.load()}
                  icon={<RefreshCw size={14} />}
                >
                  {t("common.retry")}
                </Button>
              </div>
            )}
          </Show>
          <Show when={!reports.loading() && !reports.loadError() && reports.info()}>
            {(info) => (
              <div class="flex flex-col gap-2">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="text-label text-muted-foreground">
                    {t("clipboard.reportsCount", { count: info().count })}
                  </span>
                  <div class="flex flex-wrap gap-2">
                    <Show when={reports.canOpenFile()}>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => void reports.openFile()}
                        disabled={reports.opening()}
                        icon={<FolderOpen size={14} />}
                      >
                        {t("clipboard.reportsOpen")}
                      </Button>
                    </Show>
                    <Button
                      size="sm"
                      variant="destructive"
                      onClick={() => reports.setClearOpen(true)}
                      disabled={reports.clearing()}
                      icon={<Trash size={14} />}
                    >
                      {t("clipboard.reportsClear")}
                    </Button>
                  </div>
                </div>
                <code class="break-all rounded-md bg-muted px-2 py-1.5 font-mono text-micro text-muted-foreground">
                  {info().path}
                </code>
              </div>
            )}
          </Show>
        </div>
      </Row>

      <Dialog
        open={reports.clearOpen()}
        onOpenChange={reports.setClearOpen}
        title={t("clipboard.reportsClearTitle")}
        description={t("clipboard.reportsClearBody")}
        width="sm"
        footer={
          <>
            <Button
              variant="outline"
              onClick={() => reports.setClearOpen(false)}
              disabled={reports.clearing()}
            >
              {t("common.cancel")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => void reports.clear()}
              disabled={reports.clearing()}
              icon={<Trash size={14} />}
            >
              {t("clipboard.reportsClearConfirm")}
            </Button>
          </>
        }
      />
    </>
  );
}
