import { Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { ChevronLeft } from "../lib/icons";

/**
 * The two-pane frame every section uses.
 *
 * A list on the left and the chosen thing on the right, each scrolling on its
 * own - the shape every mail and chat client has converged on because it makes
 * "what is here" and "what is this" answerable without a page load.
 *
 * Below the pane breakpoint the detail replaces the list rather than stacking
 * under it: two scroll areas inside a phone-sized window leaves both unusable.
 * The caller owns which one is showing, because that is a routing decision.
 */
export function Workspace(props: {
  list: JSX.Element;
  detail: JSX.Element;
  /** Whether the detail replaces the list when there is no room for both. */
  detailOpen: boolean;
  /** Accessible name for the region, announced once. */
  label: string;
}) {
  return (
    <div class="flex min-h-0 flex-1 flex-col gap-3 p-3 lg:flex-row lg:gap-3">
      <div
        class={[
          "flex min-h-0 min-w-0 flex-col overflow-hidden rounded-xl border border-border bg-card",
          "lg:w-76 lg:shrink-0 xl:w-84",
          props.detailOpen ? "hidden lg:flex" : "flex",
        ]}
        // A label only reaches the accessibility tree on a role that can carry
        // one; without this the pane had a name that nothing announced.
        role="region"
        aria-label={props.label}
      >
        {props.list}
      </div>
      <div
        class={[
          "flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl border border-border bg-card",
          props.detailOpen ? "flex" : "hidden lg:flex",
        ]}
      >
        {props.detail}
      </div>
    </div>
  );
}

/**
 * A pane's title bar.
 *
 * One line for the title, an optional count, and room for the two or three
 * actions that belong to the whole pane. Panes used to each invent their own
 * header height, which made the two columns start their content at different
 * baselines two pixels apart.
 */
export function PaneHeader(props: {
  title: string;
  count?: number;
  aside?: JSX.Element;
  /** Phone only: a back affordance that returns to the list. */
  onBack?: () => void;
  backLabel?: string;
  subtitle?: JSX.Element;
  /** Draw the brand rule under the header: marks the live section. */
  live?: boolean;
}) {
  return (
    <header class="relative flex shrink-0 items-center gap-2 border-b border-border px-3 py-2.5">
      <Show when={props.onBack}>
        <button
          type="button"
          class="-ml-1 grid size-8 shrink-0 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          aria-label={props.backLabel ?? "Back"}
          onClick={() => props.onBack?.()}
        >
          <ChevronLeft size={18} aria-hidden="true" />
        </button>
      </Show>
      <div class="flex min-w-0 flex-1 flex-col">
        <div class="flex min-w-0 items-center gap-2">
          <h2 class="truncate text-heading font-semibold tracking-[-0.01em]">{props.title}</h2>
          <Show when={props.count !== undefined}>
            <span class="shrink-0 rounded-full bg-muted px-1.5 py-0.5 font-mono text-meta text-muted-foreground">
              {props.count}
            </span>
          </Show>
        </div>
        <Show when={props.subtitle}>
          <div class="truncate text-meta text-muted-foreground">{props.subtitle}</div>
        </Show>
      </div>
      <Show when={props.aside}>
        <div class="flex shrink-0 items-center gap-1">{props.aside}</div>
      </Show>
      <Show when={props.live}>
        <span class="absolute inset-x-0 -bottom-px h-0.5 flow-rule" aria-hidden="true" />
      </Show>
    </header>
  );
}

/**
 * A row in a list pane: leading mark, two lines of text, trailing meta.
 *
 * The whole row is the target, the trailing slot holds a count or a time, and
 * the selected row is marked by a left rule in the brand flow rather than a
 * full background tint - so a list with one selection still reads as a list.
 */
export function PaneRow(props: {
  selected?: boolean;
  onClick?: () => void;
  leading?: JSX.Element;
  title: string;
  subtitle?: JSX.Element;
  trailing?: JSX.Element;
  /** A one-line note under the row, full width. */
  note?: JSX.Element;
  ariaLabel?: string;
}) {
  return (
    <button
      type="button"
      class={[
        "relative flex w-full items-start gap-2.5 px-3 py-2.5 text-left transition-colors",
        props.selected ? "bg-accent/60" : "hover:bg-muted/60",
      ]}
      aria-current={props.selected ? "true" : undefined}
      aria-label={props.ariaLabel}
      onClick={() => props.onClick?.()}
    >
      <Show when={props.selected}>
        <span class="absolute inset-y-1 left-0 w-0.75 rounded-full flow-rule" aria-hidden="true" />
      </Show>
      <Show when={props.leading}>
        <span class="mt-0.5 shrink-0">{props.leading}</span>
      </Show>
      <span class="flex min-w-0 flex-1 flex-col gap-0.5">
        <span class="truncate text-body font-medium">{props.title}</span>
        <Show when={props.subtitle}>
          <span class="min-w-0 truncate text-label text-muted-foreground">{props.subtitle}</span>
        </Show>
        <Show when={props.note}>{props.note}</Show>
      </span>
      <Show when={props.trailing}>
        <span class="flex shrink-0 flex-col items-end gap-1 text-meta text-muted-foreground">
          {props.trailing}
        </span>
      </Show>
    </button>
  );
}
