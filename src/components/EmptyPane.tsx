import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@neut/ui/components/empty";

/**
 * The middle of a pane that has nothing to show yet.
 *
 * Always says what would fill it and, when there is one, offers the action that
 * starts it. An empty list that only says "nothing here" is a dead end.
 *
 * The structure is the library's empty state - header, media, title, content -
 * so every empty surface in the app is announced and spaced the same way; only
 * the type scale is this app's, because the panes use a larger title than the
 * library's default.
 */
export function EmptyPane(props: {
  icon: JSX.Element;
  title: string;
  body?: string;
  action?: JSX.Element;
  compact?: boolean;
}) {
  return (
    <Empty class={["min-w-0 flex-1", props.compact ? "gap-2 p-4 py-6" : "gap-3 p-6 py-10"]}>
      <EmptyMedia variant="icon" class="size-11 rounded-xl">
        {props.icon}
      </EmptyMedia>
      <EmptyHeader class="gap-1">
        <EmptyTitle class="text-title font-semibold">{props.title}</EmptyTitle>
        <Show when={props.body}>
          <EmptyDescription class="text-body-sm">{props.body}</EmptyDescription>
        </Show>
      </EmptyHeader>
      <Show when={props.action}>
        <EmptyContent class="w-auto">{props.action}</EmptyContent>
      </Show>
    </Empty>
  );
}
