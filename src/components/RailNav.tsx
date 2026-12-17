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
                // A rail item is a square centred in the column, not a bar
                // spanning it. A full-width fill in a 72px rail touched both
                // edges and read as a slab; the icon is the target, so the
                // highlight is the size of the icon's hit area.
                "group relative mx-auto flex size-11 items-center justify-center rounded-lg text-left transition-colors",
                "xl:mx-0 xl:h-auto xl:w-full xl:justify-start xl:gap-3 xl:px-2.5 xl:py-2.5",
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
              <span class="hidden flex-1 truncate text-sm font-medium xl:block">{t(item.key)}</span>
              <Show when={current()}>
                {/*
                  The flow rule marks the current destination, and it belongs to
                  the column rather than to the item: a bar pinned to a centred
                  square would drift with the square. Both offsets put it at 4px
                  from the window edge, which is where the eye reads the spine's
                  own margin.
                  */}
                <span
                  class="absolute inset-y-2.5 -left-2.5 w-0.75 rounded-full flow-rule xl:inset-y-1.5 xl:-left-2"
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
