import { Input as NeutInput } from "@neut/ui/components/input";
import { omit, type ComponentProps } from "solid-js";

type Props = ComponentProps<typeof NeutInput>;

export function Input(props: Props) {
  const rest = omit(props, "class");
  return <NeutInput {...rest} class={props.class} />;
}
