import {
  Tabs as NeutTabs,
  TabsContent as NeutTabsContent,
  TabsList as NeutTabsList,
  TabsTrigger as NeutTabsTrigger,
  type TabsContentProps,
  type TabsListProps,
  type TabsProps,
  type TabsTriggerProps,
} from "@neut/ui/components/tabs";
import { omit } from "solid-js";

export function Tabs(props: TabsProps) {
  const rest = omit(props, "class");
  return <NeutTabs {...rest} class={props.class} />;
}

export function TabsList(props: TabsListProps) {
  const rest = omit(props, "class", "variant");
  return <NeutTabsList {...rest} variant={props.variant ?? "line"} class={props.class} />;
}

export function TabsTrigger(props: TabsTriggerProps) {
  const rest = omit(props, "class");
  return <NeutTabsTrigger {...rest} class={props.class} />;
}

export function TabsContent(props: TabsContentProps) {
  const rest = omit(props, "class");
  return <NeutTabsContent {...rest} class={props.class} />;
}
