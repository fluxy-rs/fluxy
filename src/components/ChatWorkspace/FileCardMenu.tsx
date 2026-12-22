import { useI18n } from "../../i18n";
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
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

  return (
    <ContextMenuPortal>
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
    </ContextMenuPortal>
  );
}
