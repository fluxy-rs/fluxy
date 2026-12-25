import { For, Show } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { useI18n } from "../i18n";
import { isActivePath, navItems } from "../nav";
import { useTransferSummary } from "../state/transfers";

/**
 * The destinations.
 *
 * The badge sits on Devices rather than on a transfers entry, because a
 * transfer belongs to a conversation: the count is a reason to open that
 * section, and the conversation inside it is where the file actually is.
 */
export function RailNav() {
  const { t } = useI18n();
  const location = useLocation();
  const navigate = useNavigate();
  const queue = useTransferSummary();

  return (
    <nav
      // A 44px square needs air around it; a full-width row does not. The tight
      // 2px pitch that reads as a list in the wide layout makes the rail's
      // squares look like one tall block.
      class="flex w-full flex-col items-center gap-2 xl:items-stretch xl:gap-0.5"
      aria-label={t("nav.primary")}
    >
      <For each={navItems}>
        {(item) => {
          const Icon = item.icon;
          const current = () => isActivePath(location.pathname, item.prefix);
          // "Is anything here for me": a transfer that is moving *or* waiting on
          // a decision. A badge that only counted motion hid the one case the
          // user has to act on - an interrupted transfer - while the progress
          // line next to it correctly showed nothing happening.
          const count = () => (item.href === "/devices" ? queue().active : 0);
          const countLabel = () => t("transfers.badgeHint", { count: queue().active });
          return (
            <button
              type="button"
              class={[
                // Always carry the word with the icon: at the default 1080px
                // window the rail is the only navigation, and an icon whose
                // name appears only after a 420ms hover is a guessing game.
                // Below xl the label sits under the icon; at xl it moves beside
                // it and the item becomes a full-width navigation row.
                "group relative mx-auto flex w-16 flex-col items-center justify-center gap-1 rounded-lg px-0.5 py-1.5 text-left transition-colors",
                "xl:mx-0 xl:w-full xl:flex-row xl:justify-start xl:gap-3 xl:px-2.5 xl:py-2.5",
                current()
                  ? "bg-sidebar-accent text-sidebar-accent-foreground"
                  : "text-(--fx-spine-muted) hover:bg-sidebar-accent/60 hover:text-sidebar-foreground",
              ]}
              aria-current={current() ? "page" : undefined}
              aria-label={count() > 0 ? `${t(item.key)}, ${countLabel()}` : t(item.key)}
              title={t(item.hint)}
              onClick={() => navigate(item.href)}
            >
              <span class="grid w-full place-items-center xl:w-5 xl:place-items-start">
                <span class="relative">
                  <Icon size={20} aria-hidden="true" />
                  <Show when={count() > 0}>
                    <span
                      class="absolute -top-1.5 -right-2 grid min-w-4 place-items-center rounded-full bg-(--flow-a) px-1 text-[0.6rem] leading-4 font-semibold text-[oklch(0.22_0.03_250)]"
                      aria-hidden="true"
                      title={countLabel()}
                    >
                      {count()}
                    </span>
                  </Show>
                </span>
              </span>
              <span class="block max-w-full truncate text-meta leading-4 font-medium xl:text-sm xl:leading-normal">
                {t(item.key)}
              </span>
              <Show when={current()}>
                {/*
                  The flow rule marks the current destination, and it belongs to
                  the column rather than to the item: a bar pinned to a centred
                  square would drift with the square. Both offsets put it at 4px
                  from the window edge, which is where the eye reads the spine's
                  own margin.
                */}
                <span
                  class="absolute inset-x-3 -bottom-0.5 h-0.5 rounded-full flow-rule xl:inset-x-auto xl:inset-y-1.5 xl:-left-2 xl:bottom-auto xl:h-auto xl:w-0.75"
                  aria-hidden="true"
                />
              </Show>
            </button>
          );
        }}
      </For>
    </nav>
  );
}
