import { createEffect, createSignal } from "solid-js";
import type {
  ClipboardManualMark,
  ClipboardSensitivityKind,
  ClipboardShareView,
} from "../../bindings";
import { useI18n } from "../../i18n";
import { useEngine } from "../../state/engine";
import { toast } from "../../ui";

/// Kinds whose mask can leave a visible safe fragment when a sender redacts.
const PARTIAL_MASK_KINDS: ClipboardSensitivityKind[] = [
  "api_key",
  "bank_card",
  "credential_url",
  "secret_assignment",
  "iban",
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

function errorText(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

/**
 * The display policy and report lifecycle for one clipboard share.
 *
 * Detection off restores the pre-feature display: the raw preview when one
 * exists, except that a redacted share can only show masked text. The reveal
 * is local state, never persisted, and resets when the share identity or its
 * reveal metadata changes.
 */
export function useClipboardPreview(share: () => ClipboardShareView) {
  const engine = useEngine();
  const { t } = useI18n();
  const [revealed, setRevealed] = createSignal(false);
  const [reporting, setReporting] = createSignal(false);
  const [marking, setMarking] = createSignal(false);
  const detectionOn = () => engine.snapshot()?.settings.clipboard_detect_sensitive ?? true;

  createEffect(
    () => share().offer_id,
    (offerId, previous) => {
      if (previous !== undefined && offerId !== previous) setRevealed(false);
    },
  );
  createEffect(
    () => share().raw_preview,
    (rawPreview, previous) => {
      if (previous !== undefined && rawPreview !== previous) setRevealed(false);
    },
  );
  createEffect(
    () => share().content_redacted,
    (redacted, previous) => {
      if (previous !== undefined && redacted !== previous) setRevealed(false);
    },
  );

  const redacted = () => share().content_redacted;
  const sensitive = () =>
    detectionOn() && (share().sensitivity !== "normal" || share().sensitivity_kinds.length > 0);
  const revealable = () => detectionOn() && !redacted() && share().raw_preview !== null;
  // A redacted share is still sensitive, but these kinds keep a partial mask
  // (an API-key prefix/last four, a card's last four, a credential URL host, or
  // a secret assignment's key name). Allow the whole-value sensitive mark only
  // while such a fragment is on screen; marking not sensitive stays blocked
  // because the original payload is unrecoverable.
  const redactedCanHideMore = () =>
    redacted() && share().sensitivity_kinds.some((kind) => PARTIAL_MASK_KINDS.includes(kind));
  const canMarkSensitive = () => detectionOn() && (!sensitive() || redactedCanHideMore());
  const canMarkNotSensitive = () => detectionOn() && sensitive() && !redacted();
  const showingRaw = () => revealable() && revealed();
  const badgeLabel = () => {
    const kinds = share()
      .sensitivity_kinds.map((kind) => t(KIND_KEYS[kind]))
      .join(t("clipboard.kindSeparator"));
    return kinds ? t("clipboard.sensitiveBadge", { kinds }) : t("clipboard.sensitiveLabel");
  };
  const previewText = () => {
    if (!detectionOn()) {
      const plain = redacted() ? share().preview : (share().raw_preview ?? share().preview);
      return plain || t("clipboard.previewEmpty");
    }
    return (showingRaw() ? share().raw_preview : share().preview) || t("clipboard.previewEmpty");
  };
  const revealLabel = () => (showingRaw() ? t("clipboard.hide") : t("clipboard.show"));
  const revealAriaLabel = () =>
    showingRaw() ? t("clipboard.hideRawPreview") : t("clipboard.showRawPreview");

  function toggleReveal() {
    setRevealed((current) => !current);
  }

  async function report() {
    if (reporting()) return;
    setReporting(true);
    try {
      const info = await engine.reportClipboardFalsePositive(share().offer_id);
      toast.success(t("clipboard.reportSuccess", { count: info.count, path: info.path }));
    } catch (cause) {
      toast.error(t("clipboard.reportFailed", { message: errorText(cause) }));
    } finally {
      setReporting(false);
    }
  }

  async function markShare(mark: ClipboardManualMark) {
    if (marking()) return;
    setMarking(true);
    try {
      await engine.markClipboardShare(share().offer_id, mark);
      toast.success(
        t(mark === "sensitive" ? "clipboard.markSensitiveDone" : "clipboard.markNotSensitiveDone"),
      );
    } catch (cause) {
      toast.error(t("clipboard.markFailed", { message: errorText(cause) }));
    } finally {
      setMarking(false);
    }
  }

  return {
    detectionOn,
    redacted,
    sensitive,
    revealable,
    showingRaw,
    canMarkSensitive,
    canMarkNotSensitive,
    badgeLabel,
    previewText,
    revealLabel,
    revealAriaLabel,
    reporting,
    marking,
    toggleReveal,
    report,
    markShare,
  };
}
