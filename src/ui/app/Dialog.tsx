import {
  Dialog as NeutDialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  type DialogProps,
} from "@neut/ui/components/dialog";
import { X } from "../../lib/icons";
import { useI18n } from "../../i18n";
import { Show, createEffect, omit } from "solid-js";
import type { JSX } from "@solidjs/web";

export type AppDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  children?: JSX.Element;
  footer?: JSX.Element;
  trigger?: JSX.Element;
  width?: "sm" | "md";
  /**
   * Some triggers are re-created while their dialog is open (the rotate button
   * re-renders after every attempt). The library restores focus to whatever was
   * focused at open time; when that element is gone this is the fallback.
   */
  returnFocus?: HTMLElement | null;
  /**
   * When false the dialog can only be closed by its own buttons: Escape, a
   * click on the backdrop and the corner X are all ignored. A prompt whose
   * answer unlocks something has to stay answerable.
   */
  dismissible?: boolean;
  /** Extra classes for the content surface, e.g. a chooser that fixes its own height. */
  contentClass?: string;
  /** Extra classes for the body wrapper around `children`. */
  bodyClass?: string;
} & Omit<DialogProps, "open" | "onOpenChange" | "children">;

export function Dialog(props: AppDialogProps) {
  const { t } = useI18n();
  const rest = omit(
    props,
    "open",
    "onOpenChange",
    "title",
    "description",
    "children",
    "footer",
    "trigger",
    "width",
    "returnFocus",
    "dismissible",
    "contentClass",
    "bodyClass",
    "class",
  );

  createEffect(
    () => props.open,
    (open, previous) => {
      if (open || previous === undefined) return;
      const target = props.returnFocus;
      if (!target?.isConnected) return;
      const timer = window.setTimeout(() => {
        if (!props.open) target.focus();
      }, 0);
      return () => window.clearTimeout(timer);
    },
  );

  return (
    <NeutDialog
      {...rest}
      open={props.open}
      onOpenChange={(open) => {
        // A prompt that unlocks a blocked transfer must be answered, not
        // dismissed; its own buttons are the only way out.
        if (!open && props.dismissible === false) return;
        props.onOpenChange(open);
      }}
      dismissOnEscape={props.dismissible !== false}
      class={props.class}
    >
      {props.trigger}
      <DialogContent
        // `fx-dialog` is the app's own surface rule, not a utility: the
        // library's dialog paints itself with a fixed light background and a
        // dark variant, and this app's Tailwind pass emits an unrelated
        // white-background utility into a later layer, which outranks that
        // dark variant and left every dialog white-on-white in the dark theme.
        // A named rule with the tokens keeps the surface correct in both.
        class={[
          "fx-dialog max-w-lg gap-4 overflow-x-hidden p-5",
          props.width === "sm" ? "max-w-sm" : "",
          props.contentClass ?? "",
        ]}
        dismissOnOverlayClick={props.dismissible !== false}
        showCloseButton={false}
      >
        <DialogHeader>
          <DialogTitle>{props.title}</DialogTitle>
          <Show when={props.description}>
            <DialogDescription>{props.description}</DialogDescription>
          </Show>
        </DialogHeader>
        <Show when={props.children}>
          <div class={["flex flex-col gap-3 text-sm", props.bodyClass ?? ""]}>{props.children}</div>
        </Show>
        <Show when={props.footer}>
          <DialogFooter>{props.footer}</DialogFooter>
        </Show>
        <Show when={props.dismissible !== false}>
          <DialogClose
            class="absolute top-3 right-3 grid size-7 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            aria-label={t("common.close")}
          >
            <X size={15} aria-hidden="true" />
          </DialogClose>
        </Show>
      </DialogContent>
    </NeutDialog>
  );
}
