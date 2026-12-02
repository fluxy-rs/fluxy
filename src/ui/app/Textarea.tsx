import { Textarea as NeutTextarea } from "@neut/ui/components/textarea";
import { omit, type ComponentProps } from "solid-js";

type Props = ComponentProps<typeof NeutTextarea>;

/**
 * The chat composer's textarea.
 *
 * No application styling of its own: the library's field already carries the
 * border, focus ring, sizing and disabled states. This exists so the composer
 * imports from `../ui` like every other control instead of reaching into the
 * component tree.
 */
export function Textarea(props: Props) {
  const rest = omit(props);
  return <NeutTextarea {...rest} />;
}
