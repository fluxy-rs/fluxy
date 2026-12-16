import type { JSX } from "@solidjs/web";

/** One way to add a device: a glyph, what it does, and the button that starts it. */
export function AddMethod(props: {
  icon: JSX.Element;
  title: string;
  body: string;
  action: JSX.Element;
}) {
  return (
    <div class="flex items-center gap-3 rounded-lg border border-border px-3 py-2.5">
      <span class="grid size-9 shrink-0 place-items-center rounded-lg bg-muted text-muted-foreground">
        {props.icon}
      </span>
      <div class="min-w-0 flex-1">
        <p class="text-body font-medium">{props.title}</p>
        <p class="text-label text-muted-foreground">{props.body}</p>
      </div>
      <div class="shrink-0">{props.action}</div>
    </div>
  );
}
