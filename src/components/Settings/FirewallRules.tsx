import { For, createSignal } from "solid-js";
import { useI18n } from "../../i18n";
import { Button, toast } from "../../ui";
import { copyText } from "../../lib/format";
import { Copy } from "../../lib/icons";

/**
 * The three commands that open the ports, per platform.
 *
 * Collapsed by default: most people never need them, and the ones who do are
 * already reading the ports above. Each command is filled in with this
 * install's real port numbers, because a rule for the wrong port is worse than
 * no rule - it looks done.
 */
export function FirewallRules(props: { discoveryPort: number; transferPort: string }) {
  const { t } = useI18n();
  const [open, setOpen] = createSignal(false);

  const fill = (template: string, includePort = true) => {
    let value = template.split("{discovery}").join(String(props.discoveryPort));
    if (includePort) value = value.split("{port}").join(props.transferPort);
    return value;
  };

  const rules = (): Array<[string, string]> => [
    ["help.windowsTitle", fill(t("help.windowsCommand"))],
    ["help.macosTitle", t("help.macosCommand")],
    ["help.linuxTitle", fill(t("help.linuxCommand"))],
  ];

  async function copy(value: string) {
    if (await copyText(value)) toast.success(t("common.copied"));
    else toast.error(t("common.copyFailed"));
  }

  return (
    <div class="border-t border-border">
      <button
        type="button"
        class="flex w-full items-center justify-between px-4 py-2.5 text-label font-medium transition-colors hover:bg-muted/40"
        aria-expanded={open() ? "true" : "false"}
        onClick={() => setOpen(!open())}
      >
        {open() ? t("help.hideRules") : t("help.showRules")}
        <span
          class={["text-muted-foreground transition-transform", { "rotate-180": open() }]}
          aria-hidden="true"
        >
          ⌄
        </span>
      </button>
      <For each={open() ? rules() : []}>
        {([key, command]) => (
          <div class="border-t border-border px-4 py-2.5">
            <div class="flex items-center justify-between gap-2">
              <h3 class="text-label font-medium">{t(key)}</h3>
              <Button
                variant="ghost"
                size="xs"
                icon={<Copy size={12} />}
                onClick={() => void copy(command)}
              >
                {t("help.copyRule")}
              </Button>
            </div>
            <pre class="mt-1 overflow-x-auto rounded bg-muted px-2 py-1 font-mono text-micro whitespace-pre-wrap break-all">
              {command}
            </pre>
          </div>
        )}
      </For>
    </div>
  );
}
