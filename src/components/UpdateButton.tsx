import { Show } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { CircleArrowUp } from "../lib/icons";
import { useI18n } from "../i18n";
import { useUpdate } from "../state/update";

/// The upgrade entry point in the rail.
///
/// It answers "is there a newer version" without opening anything: the badge
/// appears as soon as the launch check finds one, and a click lands on the
/// settings section that owns the install button. Installing from here would
/// hide the version and the release notes behind an icon.
export function UpdateButton() {
  const { t } = useI18n();
  const navigate = useNavigate();
  const update = useUpdate();

  const available = () => update.info();
  const label = () => {
    const info = available();
    return info
      ? t("settings.update.availableTitle", { version: info.version })
      : t("settings.update.title");
  };

  function open() {
    // A click with nothing known yet is a request to look now.
    if (!available() && !update.busy()) void update.check();
    navigate("/settings");
  }

  return (
    <button
      type="button"
      class="relative grid size-9 place-items-center rounded-lg text-[var(--sidebar-foreground)] transition-colors hover:bg-white/10 hover:text-[var(--sidebar-foreground)]"
      aria-label={label()}
      title={label()}
      onClick={open}
    >
      <CircleArrowUp size={19} aria-hidden="true" />
      <Show when={available()}>
        <span
          class="absolute top-1 right-1 size-1.5 rounded-full bg-[var(--warning)]"
          aria-hidden="true"
        />
      </Show>
    </button>
  );
}
