import { Show, createEffect, createSignal, createUniqueId } from "solid-js";
import type { ClipboardSensitivityKind, ClipboardShareView } from "../../bindings";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { ShieldAlert } from "../../lib/icons";
import { useEngine } from "../../state/engine";
import { Button, toast } from "../../ui";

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
};

function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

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
  const engine = useEngine();
  const { t } = useI18n();
  const previewId = createUniqueId();
  const [revealed, setRevealed] = createSignal(false);
  const [reporting, setReporting] = createSignal(false);
  const detectionOn = () => engine.snapshot()?.settings.clipboard_detect_sensitive ?? true;

  createEffect(
    () => props.share.offer_id,
    (offerId, previous) => {
      if (previous !== undefined && offerId !== previous) setRevealed(false);
    },
  );
  createEffect(
    () => props.share.raw_preview,
    (rawPreview, previous) => {
      if (previous !== undefined && rawPreview !== previous) setRevealed(false);
    },
  );
  createEffect(
    () => props.share.content_redacted,
    (redacted, previous) => {
      if (previous !== undefined && redacted !== previous) setRevealed(false);
    },
  );

  const sensitive = () =>
    detectionOn() &&
    (props.share.sensitivity !== "normal" || props.share.sensitivity_kinds.length > 0);
  const revealable = () =>
    detectionOn() && !props.share.content_redacted && props.share.raw_preview !== null;
  const showingRaw = () => revealable() && revealed();
  const badgeLabel = () => {
    const kinds = props.share.sensitivity_kinds
      .map((kind) => t(KIND_KEYS[kind]))
      .join(t("clipboard.kindSeparator"));
    return kinds ? t("clipboard.sensitiveBadge", { kinds }) : t("clipboard.sensitiveLabel");
  };
  const previewText = () => {
    if (!detectionOn()) {
      // Detection off restores the pre-feature display: the raw preview when
      // one exists, except that a redacted share can only show masked text.
      const plain = props.share.content_redacted
        ? props.share.preview
        : (props.share.raw_preview ?? props.share.preview);
      return plain || t("clipboard.previewEmpty");
    }
    return (
      (showingRaw() ? props.share.raw_preview : props.share.preview) || t("clipboard.previewEmpty")
    );
  };

  function toggleReveal() {
    setRevealed((current) => !current);
  }

  async function report() {
    if (reporting()) return;
    setReporting(true);
    try {
      const info = await engine.reportClipboardFalsePositive(props.share.offer_id);
      toast.success(t("clipboard.reportSuccess", { count: info.count, path: info.path }));
    } catch (cause) {
      toast.error(t("clipboard.reportFailed", { message: errorText(cause) }));
    } finally {
      setReporting(false);
    }
  }

  return (
    <div class={["flex min-w-0 flex-col", props.compact ? "gap-1" : "gap-1.5"]}>
      <Show when={sensitive() || revealable()}>
        <div class="flex flex-wrap items-center gap-1.5">
          <Show when={sensitive()}>
            <span class="inline-flex items-center gap-1 rounded-full bg-warning/15 px-2 py-0.5 text-micro font-medium text-warning">
              <ShieldAlert size={11} aria-hidden="true" />
              {badgeLabel()}
            </span>
          </Show>
          <Show when={revealable()}>
            <Button
              size="xs"
              variant="outline"
              aria-label={
                showingRaw() ? t("clipboard.hideRawPreview") : t("clipboard.showRawPreview")
              }
              aria-expanded={ariaBoolean(showingRaw())}
              aria-controls={previewId}
              onClick={toggleReveal}
            >
              {showingRaw() ? t("clipboard.hide") : t("clipboard.show")}
            </Button>
          </Show>
          <Show when={sensitive()}>
            <Button size="xs" variant="ghost" disabled={reporting()} onClick={() => void report()}>
              {t("clipboard.reportFalsePositive")}
            </Button>
          </Show>
        </div>
      </Show>
      <Show when={props.share.content_redacted}>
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
        {previewText()}
      </p>
    </div>
  );
}
