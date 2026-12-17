import { useI18n } from "../i18n";
import { PaneHeader } from "../components/Workspace";
import { ClipboardPane } from "../components/Clipboard/ClipboardPane";

/**
 * The clipboard section.
 *
 * It is a page rather than a pane pair because there is nothing to select: the
 * subject is always "this clipboard and the devices that may see it", and
 * splitting that into a list and a detail would have meant inventing a
 * selection that does not exist.
 */
export function ClipboardPage() {
  const { t } = useI18n();
  return (
    <div class="flex min-h-0 flex-1 flex-col">
      <div class="mx-auto flex min-h-0 w-full max-w-5xl flex-1 flex-col overflow-hidden p-3">
        <div class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-card">
          <PaneHeader
            title={t("clipboard.title")}
            subtitle={t("clipboard.subtitle")}
            aside={
              <span class="flex items-center gap-1 rounded-full border border-border px-2 py-0.5 text-micro text-muted-foreground">
                {t("clipboard.manualSend")}
              </span>
            }
          />
          <ClipboardPane />
        </div>
      </div>
    </div>
  );
}
