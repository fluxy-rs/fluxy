import { For, Show } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { useI18n } from "../i18n";
import { isActivePath, navItems } from "../nav";
import { useTransferSummary } from "../state/transfers";

/**
 * The phone shape of the spine: three targets along the bottom.
 *
 * It repeats the destinations rather than folding them into a drawer, because
 * every one of them is a place you go back to - a drawer would make the app
 * feel one level deeper than it is. The transfer count rides on Devices, where
 * the conversations that own those transfers are.
 */
export function TabBar() {
  const { t } = useI18n();
  const location = useLocation();
  const navigate = useNavigate();
  const queue = useTransferSummary();

  return (
    <nav
      class="flex shrink-0 items-stretch border-t border-border bg-card pb-safe"
      aria-label={t("nav.primary")}
    >
      <For each={navItems}>
        {(item) => {
          const Icon = item.icon;
          const current = () => isActivePath(location.pathname, item.prefix);
          const count = () => (item.href === "/devices" ? queue().active : 0);
          return (
            <button
              type="button"
              class={[
                "relative flex flex-1 flex-col items-center gap-1 px-1 pt-2 pb-1.5 text-meta transition-colors",
                current() ? "text-foreground" : "text-muted-foreground",
              ]}
              aria-label={
                count() > 0
                  ? `${t(item.key)}, ${t("transfers.badgeHint", { count: count() })}`
                  : t(item.key)
              }
              aria-current={current() ? "page" : undefined}
              onClick={() => navigate(item.href)}
            >
              <span class="relative">
                <Icon size={21} aria-hidden="true" />
                <Show when={count() > 0}>
                  <span
                    class="absolute -top-1 -right-2 grid min-w-4 place-items-center rounded-full bg-(--flow-a) px-1 text-[0.6rem] leading-4 font-semibold text-[oklch(0.22_0.03_250)]"
                    aria-hidden="true"
                  >
                    {count()}
                  </span>
                </Show>
              </span>
              <span class="truncate">{t(item.key)}</span>
              <Show when={current()}>
                <span
                  class="absolute inset-x-5 top-0 h-0.5 rounded-full flow-rule"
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
