import type { ChatMessageView, TransferSummary } from "../../bindings";

/** One line of a conversation: a message or a file, both timed. */
export type TimelineEntry =
  | { kind: "text"; at: number; message: ChatMessageView }
  | { kind: "file"; at: number; transfer: TransferSummary };

/** What a long press was aimed at. The two kinds share a menu, not its items. */
export type MenuTarget =
  | { kind: "file"; transfer: TransferSummary }
  | { kind: "text"; message: ChatMessageView };

/** The box the menu hangs from: the whole message, so it can sit above or below. */
export type MenuAnchor = { x: number; y: number; width: number; height: number };

/** The actions a text message's desktop context menu can run. */
export type TextMenuAction = "copy" | "forward" | "select" | "hide";
