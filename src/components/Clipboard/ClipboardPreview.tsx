import { Show, createUniqueId } from "solid-js";
import type { ClipboardShareView } from "../../bindings";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { ShieldAlert } from "../../lib/icons";
import { Button } from "../../ui";
import { useClipboardPreview } from "./useClipboardPreview";

/**
 * The one place a clipboard share renders its text.
 *
 * The masked preview is the only string shown until someone explicitly asks
 * for the raw preview; the reveal is local state, never persisted, and resets
 * when the share identity or its reveal metadata changes. With detection off
 * the raw preview (when present) is the default and no controls are shown; a
 * redacted share never reveals anything.
 */
export function ClipboardPreview(props: { share: ClipboardShareView; compact?: boolean }) {
  const { t } = useI18n();
  const previewId = createUniqueId();
  const preview = useClipboardPreview(() => props.share);

  return (
    <div class={["flex min-w-0 flex-col", props.compact ? "gap-1" : "gap-1.5"]}>
      <Show when={preview.sensitive() || preview.revealable() || preview.canMarkSensitive()}>
        <div class="flex flex-wrap items-center gap-1.5">
          <Show when={preview.sensitive()}>
            <span class="inline-flex items-center gap-1 rounded-full bg-warning/15 px-2 py-0.5 text-micro font-medium text-warning">
              <ShieldAlert size={11} aria-hidden="true" />
              {preview.badgeLabel()}
            </span>
          </Show>
          <Show when={preview.revealable()}>
            <Button
              size="xs"
              variant="outline"
              aria-label={preview.revealAriaLabel()}
              aria-expanded={ariaBoolean(preview.showingRaw())}
              aria-controls={previewId}
              onClick={preview.toggleReveal}
            >
              {preview.revealLabel()}
            </Button>
          </Show>
          <Show when={preview.canMarkSensitive()}>
            <Button
              size="xs"
              variant="ghost"
              disabled={preview.marking() || preview.reporting()}
              onClick={() => void preview.markShare("sensitive")}
            >
              {preview.marking() ? t("clipboard.marking") : t("clipboard.markSensitive")}
            </Button>
          </Show>
          <Show when={preview.canMarkNotSensitive()}>
            <Button
              size="xs"
              variant="ghost"
              disabled={preview.marking() || preview.reporting()}
              onClick={() => void preview.markShare("not_sensitive")}
            >
              {preview.marking() ? t("clipboard.marking") : t("clipboard.markNotSensitive")}
            </Button>
          </Show>
          <Show when={preview.sensitive()}>
            <Button
              size="xs"
              variant="ghost"
              disabled={preview.reporting()}
              onClick={() => void preview.report()}
            >
              {t("clipboard.reportFalsePositive")}
            </Button>
          </Show>
        </div>
      </Show>
      <Show when={preview.redacted()}>
        <p class="text-micro text-muted-foreground">{t("clipboard.redactedNotice")}</p>
      </Show>
      <p
        id={previewId}
        class={[
          props.compact
            ? "truncate text-micro text-muted-foreground"
            : "line-clamp-3 rounded-md bg-muted px-2 py-1.5 text-label",
        ]}
      >
        {preview.previewText()}
      </p>
    </div>
  );
}
