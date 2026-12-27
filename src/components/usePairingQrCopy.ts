import { useI18n } from "../i18n";
import { copyText } from "../lib/format";
import { toast } from "../ui";

/** Copy the pairing fingerprint and own its clipboard/toast feedback. */
export function usePairingQrCopy() {
  const { t } = useI18n();
  return async (fingerprint: string): Promise<void> => {
    if (await copyText(fingerprint)) toast.success(t("common.copied"));
    else toast.error(t("common.copyFailed"));
  };
}
