import { Show } from "solid-js";
import { platformLabel } from "../lib/platform";

/**
 * A device, as a mark.
 *
 * Not an image and not an avatar library: every peer is a name and a platform,
 * and the only honest picture of a machine is its shape plus the letter that
 * tells two of the same kind apart. The platform itself is spelled out below
 * the name everywhere this appears, so the mark does not have to carry it.
 */
export function PeerAvatar(props: {
  name: string;
  platform: string;
  online?: boolean;
  size?: "sm" | "md" | "lg";
}) {
  const box = () => {
    if (props.size === "lg") return "size-12 rounded-2xl text-heading";
    if (props.size === "sm") return "size-8 rounded-lg text-label";
    return "size-10 rounded-xl text-title";
  };
  const name = () => props.name.trim() || platformLabel(props.platform);

  return (
    <span class="relative inline-grid shrink-0" aria-hidden="true">
      <span
        class={[
          "grid place-items-center border border-border bg-muted font-semibold text-muted-foreground",
          box(),
        ]}
      >
        {name().slice(0, 1).toUpperCase()}
      </span>
      <Show when={props.online}>
        <span class="absolute -right-0.5 -bottom-0.5 grid size-3.5 place-items-center rounded-full bg-card">
          <span class="size-2 rounded-full bg-(--flow-a)" />
        </span>
      </Show>
    </span>
  );
}
