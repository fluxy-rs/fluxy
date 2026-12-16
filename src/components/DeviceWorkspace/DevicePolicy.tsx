import { For } from "solid-js";
import type { ClipboardReceivePolicy, PeerSummary } from "../../bindings";
import { useEngine } from "../../state/engine";
import { useI18n } from "../../i18n";
import { ToggleGroup, ToggleGroupItem } from "@neut/ui/components/toggle-group";
import { toast } from "../../ui";

/**
 * How this device is allowed to behave towards that one.
 *
 * Both choices are write-through: setting one is setting it, and the runtime
 * persists it. They are deliberately side by side because they answer the same
 * question from two directions - what may arrive from here, and what may
 * arrive at all.
 */
export function DevicePolicy(props: { peer: PeerSummary }) {
  const engine = useEngine();
  const { t } = useI18n();

  const peer = () => props.peer;

  const autoAcceptNote = () => {
    if (peer().auto_accept === "auto") return t("devices.policyAuto");
    if (peer().auto_accept === "ask") return t("devices.policyAsk");
    return t("devices.autoAcceptInherit", {
      value: engine.snapshot()?.settings.auto_accept_transfers
        ? t("devices.policyAuto")
        : t("devices.policyAsk"),
    });
  };

  async function setClipboard(policy: ClipboardReceivePolicy) {
    if (peer().clipboard_policy === policy) return;
    try {
      await engine.setClipboardPolicy(peer().device_id, policy);
      toast.success(t("devices.policySaved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }

  async function setAutoAccept(policy: PeerSummary["auto_accept"]) {
    if (peer().auto_accept === policy) return;
    try {
      await engine.setDeviceAutoAccept(peer().device_id, policy);
      toast.success(t("devices.policySaved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }

  return (
    <section class="flex flex-col gap-3 rounded-lg border border-border p-3">
      <div>
        <p class="text-body font-medium">{t("devices.clipboardHeading")}</p>
        <p class="text-label text-muted-foreground">{t("devices.clipboardBody")}</p>
      </div>
      <Choice
        label={t("devices.clipboardHeading")}
        value={peer().clipboard_policy}
        options={[
          ["ask", t("devices.policyAsk")],
          ["auto", t("devices.policyAuto")],
          ["reject", t("devices.policyReject")],
        ]}
        onSelect={(value) => void setClipboard(value as ClipboardReceivePolicy)}
      />

      <div class="border-t border-border pt-3">
        <p class="text-body font-medium">{t("devices.autoAcceptHeading")}</p>
        <p class="text-label text-muted-foreground">{autoAcceptNote()}</p>
      </div>
      <Choice
        label={t("devices.autoAcceptHeading")}
        value={peer().auto_accept}
        options={[
          ["inherit", t("devices.policyInherit")],
          ["auto", t("devices.policyAuto")],
          ["ask", t("devices.policyAsk")],
        ]}
        onSelect={(value) => void setAutoAccept(value as PeerSummary["auto_accept"])}
      />
    </section>
  );
}

/**
 * A small set of alternatives where the chosen one is the label.
 *
 * It is the library's toggle group rather than a row of `<button aria-pressed>`:
 * one tab stop per group with arrow keys inside it, the selected item announced
 * as pressed, and no hand-written hover and focus states to keep in step with
 * the rest of the app.
 */
function Choice(props: {
  label: string;
  value: string;
  options: Array<[string, string]>;
  onSelect: (value: string) => void;
}) {
  return (
    <ToggleGroup
      value={props.value}
      aria-label={props.label}
      variant="outline"
      size="sm"
      onValueChange={(value) => {
        // Single-select groups report a scalar; an empty value is a
        // deselection, which this policy cannot express - the device always
        // has one of the three answers.
        if (typeof value === "string" && value) props.onSelect(value);
      }}
    >
      <For each={props.options}>
        {([value, label]) => (
          <ToggleGroupItem value={value} class="fx-choice">
            {label}
          </ToggleGroupItem>
        )}
      </For>
    </ToggleGroup>
  );
}
