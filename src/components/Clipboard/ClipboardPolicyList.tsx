import { For, Show, createSignal } from "solid-js";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { PeerAvatar } from "../PeerAvatar";
import { ariaBoolean } from "../../lib/aria";
import type { ClipboardReceivePolicy, PeerSummary } from "../../bindings";
import { toast } from "../../ui";

/**
 * How each trusted device is allowed to change this clipboard.
 *
 * One row per device, collapsed to the answer it is currently on; opening a row
 * shows the three choices. The previous build printed all three buttons for
 * every device at once - a wall of controls saying the same thing nine times.
 */
export function ClipboardPolicyList() {
  const engine = useEngine();
  const { t } = useI18n();
  const [open, setOpen] = createSignal<string | null>(null);

  const trusted = (): PeerSummary[] =>
    (engine.snapshot()?.peers ?? []).filter((peer) => peer.trusted);

  async function setPolicy(peer: PeerSummary, policy: ClipboardReceivePolicy) {
    if (peer.clipboard_policy === policy) return;
    try {
      await engine.setClipboardPolicy(peer.device_id, policy);
    } catch (cause) {
      toast.error(cause instanceof Error ? cause.message : String(cause));
    }
  }
  const label = (policy: ClipboardReceivePolicy) =>
    t(
      policy === "auto"
        ? "clipboard.policyAuto"
        : policy === "reject"
          ? "clipboard.policyReject"
          : "clipboard.policyAsk",
    );
  const body = (policy: ClipboardReceivePolicy) =>
    t(
      policy === "auto"
        ? "clipboard.policyAutoBody"
        : policy === "reject"
          ? "clipboard.policyRejectBody"
          : "clipboard.policyAskBody",
    );

  return (
    <Show
      when={trusted().length > 0}
      fallback={
        <p class="px-4 py-3 text-label text-muted-foreground">{t("clipboard.policyEmpty")}</p>
      }
    >
      <ul class="divide-y divide-border">
        <For each={trusted()}>
          {(peer) => (
            <li class="px-4 py-2.5">
              <button
                type="button"
                class="flex w-full items-center gap-2.5 text-left"
                aria-expanded={ariaBoolean(open() === peer.device_id)}
                onClick={() => setOpen(open() === peer.device_id ? null : peer.device_id)}
              >
                <PeerAvatar
                  size="sm"
                  name={peer.name}
                  platform={peer.platform}
                  online={peer.online}
                />
                <span class="flex min-w-0 flex-1 flex-col">
                  <span class="truncate text-body-sm font-medium">{peer.name}</span>
                  <span class="truncate text-micro text-muted-foreground">
                    {body(peer.clipboard_policy)}
                  </span>
                </span>
                <span
                  class={[
                    "shrink-0 rounded-full px-2 py-0.5 text-micro font-medium",
                    peer.clipboard_policy === "auto"
                      ? "bg-warning/15 text-warning"
                      : peer.clipboard_policy === "reject"
                        ? "bg-muted text-muted-foreground"
                        : "bg-accent text-accent-foreground",
                  ]}
                >
                  {label(peer.clipboard_policy)}
                </span>
              </button>
              <Show when={open() === peer.device_id}>
                <div
                  class="mt-2 flex gap-1"
                  role="group"
                  aria-label={t("clipboard.policyFor", { name: peer.name })}
                >
                  <For
                    each={
                      [
                        ["ask", "clipboard.policyAsk"],
                        ["auto", "clipboard.policyAuto"],
                        ["reject", "clipboard.policyReject"],
                      ] as Array<[ClipboardReceivePolicy, string]>
                    }
                  >
                    {([value, key]) => (
                      <button
                        type="button"
                        class={[
                          "rounded-md border px-2.5 py-1 text-label transition-colors",
                          peer.clipboard_policy === value
                            ? "border-primary bg-primary text-primary-foreground"
                            : "border-border text-muted-foreground hover:bg-muted hover:text-foreground",
                        ]}
                        aria-pressed={ariaBoolean(peer.clipboard_policy === value)}
                        onClick={() => void setPolicy(peer, value)}
                      >
                        {t(key)}
                      </button>
                    )}
                  </For>
                </div>
              </Show>
            </li>
          )}
        </For>
      </ul>
      <Show when={trusted().some((peer) => peer.clipboard_policy === "auto")}>
        <p class="border-t border-border bg-warning/10 px-4 py-2 text-micro text-warning">
          {t("clipboard.policyWarning")}
        </p>
      </Show>
    </Show>
  );
}
