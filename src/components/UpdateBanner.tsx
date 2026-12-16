import { Show } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { useI18n } from "../i18n";
import { useUpdate } from "../state/update";
import { ArrowUpRight, X } from "../lib/icons";

/**
 * One line, only when there is something to say.
 *
 * A new version used to be an icon in the rail whose only label was a title
 * attribute; on a phone, where there is no hover and no rail, it was invisible
 * entirely. It is a strip now: it appears above the content when a release is
 * available, and clicking it goes to the update panel in Settings, where the
 * download, the notes and the restart button already are.
 */
export function UpdateBanner() {
  const { t } = useI18n();
  const update = useUpdate();
  const navigate = useNavigate();
  const available = () =>
    update.phase() === "available" && !update.dismissed() ? update.info() : null;

  return (
    <Show when={available()}>
      {(info) => (
        <div class="flex shrink-0 items-center gap-2 border-b border-border bg-accent px-3 py-1.5 text-accent-foreground">
          <button
            type="button"
            class="flex min-w-0 flex-1 items-center gap-2 text-left text-label"
            onClick={() => navigate("/settings/about")}
          >
            <ArrowUpRight size={14} aria-hidden="true" />
            <span class="truncate font-medium">
              {t("settings.update.available", { version: info().version })}
            </span>
            <span class="hidden truncate opacity-70 sm:inline">
              {t("settings.update.bannerHint")}
            </span>
          </button>
          <button
            type="button"
            class="grid size-6 shrink-0 place-items-center rounded text-accent-foreground/70 transition-colors hover:bg-accent-foreground/10 hover:text-accent-foreground"
            aria-label={t("common.close")}
            onClick={() => update.dismiss()}
          >
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      )}
    </Show>
  );
}
