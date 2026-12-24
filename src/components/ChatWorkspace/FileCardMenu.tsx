import { useI18n } from "../../i18n";
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
} from "@neut/ui/components/context-menu";

/** The desktop right-click menu: reveal, delete, details, forward. */
export function FileCardMenu(props: {
  canForward: boolean;
  onReveal: () => void;
  onDelete: () => void;
  onDetails: () => void;
  onForward: () => void;
}) {
  const { t } = useI18n();

  // ContextMenuContent already renders its own Portal. Wrapping it in
  // ContextMenuPortal nests two portals; the inner content then inherits a
  // delegated-event host of document.body, so Solid cannot find the trigger's
  // owner and every item's onClick is silently dropped.
  return (
    <ContextMenuContent>
      <ContextMenuItem onClick={() => props.onReveal()}>
        {t("transfers.menuReveal")}
      </ContextMenuItem>
      <ContextMenuItem variant="destructive" onClick={() => props.onDelete()}>
        {t("transfers.menuDelete")}
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => props.onDetails()}>
        {t("transfers.menuDetails")}
      </ContextMenuItem>
      <ContextMenuItem disabled={!props.canForward} onClick={() => props.onForward()}>
        {t("transfers.menuForward")}
      </ContextMenuItem>
    </ContextMenuContent>
  );
}
