import { useI18n } from "../../i18n";
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
} from "@neut/ui/components/context-menu";
import type { TextMenuAction } from "./ChatWorkspace.types";

/**
 * The desktop right-click menu for a text message.
 *
 * It offers the same four actions as the long-press panel, but as a vertical
 * menu at the pointer rather than a grid floating over the bubble. The actions
 * run through the shared `onTextAction` switch, so both entrances do the same
 * thing even though their layout differs.
 */
export function TextBubbleMenu(props: { onAction: (action: TextMenuAction) => void }) {
  const { t } = useI18n();

  return (
    <ContextMenuContent>
      <ContextMenuItem onClick={() => props.onAction("copy")}>{t("chat.copy")}</ContextMenuItem>
      <ContextMenuItem onClick={() => props.onAction("forward")}>
        {t("chat.forward")}
      </ContextMenuItem>
      <ContextMenuItem onClick={() => props.onAction("select")}>
        {t("chat.selectText")}
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem variant="destructive" onClick={() => props.onAction("hide")}>
        {t("chat.delete")}
      </ContextMenuItem>
    </ContextMenuContent>
  );
}
