/**
 * The one place the app gets its controls from.
 *
 * What is re-exported here is the library's component under a single path, with
 * no wrapper in between: an `Input` that only forwarded its props was a file to
 * open, read and maintain for nothing. What stays a component is what actually
 * adds something - the dialog's title/footer shape, the toast's configuration,
 * the progress label - and the reason each earns its file is written at the top
 * of it. Anything with no consumer is deleted rather than carried.
 */
export { Button, type ButtonProps } from "@neut/ui/components/button";
export { Input } from "@neut/ui/components/input";
export { Textarea } from "@neut/ui/components/textarea";
export { Dialog, type AppDialogProps } from "./app/Dialog";
export { ToastOutlet, toast } from "./app/Toast";
export { Progress } from "./app/Progress";
