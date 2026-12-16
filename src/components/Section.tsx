import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";

/**
 * A titled group of rows.
 *
 * The app had four slightly different card headers - two type scales, three
 * paddings, one of them with an icon and one without - because each page wrote
 * its own. This is the only one now: a title, an optional one-line reason, and
 * the actions that apply to the whole group.
 */
export function Section(props: {
  title: string;
  description?: string;
  aside?: JSX.Element;
  children: JSX.Element;
  /** The tone for a group that is about risk rather than configuration. */
  tone?: "default" | "warning";
  id?: string;
}) {
  return (
    <section
      class={[
        "overflow-hidden rounded-xl border bg-card",
        props.tone === "warning" ? "border-warning/40" : "border-border",
      ]}
      aria-labelledby={props.id}
    >
      <header class="flex items-start justify-between gap-3 border-b border-border px-4 py-2.5">
        <div class="min-w-0">
          <h2 id={props.id} class="text-title font-semibold tracking-[-0.01em]">
            {props.title}
          </h2>
          <Show when={props.description}>
            <p class="text-label text-muted-foreground">{props.description}</p>
          </Show>
        </div>
        <Show when={props.aside}>
          <div class="flex shrink-0 items-center gap-1.5">{props.aside}</div>
        </Show>
      </header>
      {props.children}
    </section>
  );
}

/** One line inside a Section: label and explanation left, control right. */
export function Row(props: {
  label: string;
  description?: JSX.Element;
  children?: JSX.Element;
  /** Stack the control under the text instead of beside it. */
  stacked?: boolean;
}) {
  return (
    <div
      class={[
        "flex justify-between gap-4 px-4 py-2.5 not-last:border-b not-last:border-border",
        props.stacked ? "flex-col items-stretch" : "items-center",
      ]}
    >
      <div class="flex min-w-0 flex-col gap-0.5">
        <span class="text-body font-medium">{props.label}</span>
        <Show when={props.description}>
          <span class="text-label text-muted-foreground">{props.description}</span>
        </Show>
      </div>
      <Show when={props.children}>
        <div class="flex shrink-0 items-center gap-2">{props.children}</div>
      </Show>
    </div>
  );
}
