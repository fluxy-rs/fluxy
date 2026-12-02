import { Button as NeutButton, type ButtonProps } from "@neut/ui/components/button";
import { omit } from "solid-js";

type Variant = NonNullable<ButtonProps<"button">["variant"]> | "danger";

export type AppButtonProps = Omit<ButtonProps<"button">, "variant"> & {
  variant?: Variant;
  block?: boolean;
};

function mapVariant(variant: Variant | undefined) {
  return variant === "danger" ? "destructive" : (variant ?? "primary");
}

export function Button(props: AppButtonProps) {
  const rest = omit(props, "class", "variant", "block", "type");
  return (
    <NeutButton
      {...rest}
      type={props.type ?? "button"}
      variant={mapVariant(props.variant)}
      class={props.block ? `w-full ${props.class ?? ""}` : props.class}
    />
  );
}
