import { Show } from "solid-js";

import type { TransferSummary } from "../../bindings";
import { useI18n } from "../../i18n";
import { ariaBoolean } from "../../lib/aria";
import { fileKind } from "../../lib/file-kind";
import { formatBytes, formatSpeed } from "../../lib/format";
import { failureReason } from "../../lib/transfer-errors";
import {
  AttachmentContent,
  AttachmentDescription,
  AttachmentMedia,
  AttachmentTitle,
} from "@neut/ui/components/attachment";
import { transferLabel } from "./ChatWorkspace.utils";

/** The card's ink: name, size, state, and the progress a transfer shows. */
export function AttachmentSummary(props: { transfer: TransferSummary }) {
  const { t, locale } = useI18n();
  // A batch walks through its files one at a time, so each new file re-enters
  // `preparing` while the cumulative byte counters keep climbing. Both states
  // are "moving".
  const moving = () =>
    props.transfer.state === "transferring" || props.transfer.state === "preparing";
  const percent = () =>
    props.transfer.bytes_total > 0
      ? Math.round((props.transfer.bytes_done / props.transfer.bytes_total) * 100)
      : 0;

  return (
    <>
      <AttachmentMedia>
        {(() => {
          const Kind = fileKind(props.transfer.file_name).icon;
          return <Kind size={18} aria-hidden="true" />;
        })()}
      </AttachmentMedia>
      <AttachmentContent>
        <AttachmentTitle>{props.transfer.file_name}</AttachmentTitle>
        <AttachmentDescription>
          {formatBytes(props.transfer.bytes_total)} · {transferLabel(props.transfer, t)}
          <span class={{ invisible: !moving() }}>
            {" · "}
            {percent()}%
            <Show when={props.transfer.bytes_per_second > 0}>
              {" · "}
              {formatSpeed(props.transfer.bytes_per_second)}
            </Show>
          </span>
        </AttachmentDescription>
        {/* The track stays mounted and only its ink hides: unmounting it
            mid-batch collapses the card and makes the scrollbar jump. */}
        <span
          class={[
            "mt-1 block h-1 w-full overflow-hidden rounded-full bg-muted",
            { invisible: !moving() },
          ]}
          aria-hidden={ariaBoolean(!moving())}
        >
          <span class="block h-full rounded-full bg-primary" style={{ width: `${percent()}%` }} />
        </span>
        <Show when={props.transfer.state === "failed"}>
          <span class="text-label text-destructive">
            {failureReason(
              props.transfer.error_code,
              locale(),
              props.transfer.error_message ?? t("chat.errorGeneric"),
            )}
          </span>
        </Show>
      </AttachmentContent>
    </>
  );
}
