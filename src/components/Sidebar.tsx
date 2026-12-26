import { Show } from "solid-js";
import { useEngine } from "../state/engine";
import { useI18n } from "../i18n";
import { BrandMark } from "./BrandMark";
import { RailNav } from "./RailNav";
import { RailFooter } from "./RailFooter";

/**
 * The spine: where you can go, what is moving, and what this device is.
 *
 * It is ink in both themes, because it is the only surface that never scrolls
 * away - the content can be white, grey or black and the spine still tells you
 * which app you are in. The brand's mint-to-indigo flow appears exactly twice:
 * against the active destination, and on the progress hairline of a transfer
 * that is actually running. Nothing else in the app is allowed that colour.
 *
 * Below 900 px, or on a window too short to spend height on navigation, the
 * spine gives way to the phone tab bar (see TabBar).
 */
export function Sidebar(props: { visible: boolean }) {
  const engine = useEngine();
  const { t } = useI18n();
  const status = () => engine.snapshot()?.status;

  return (
    <Show when={props.visible}>
      <aside
        class="flex h-full w-20 shrink-0 flex-col gap-1 overflow-y-auto bg-sidebar py-3 text-sidebar-foreground xl:w-54 xl:items-stretch xl:px-3"
        aria-label={t("nav.primary")}
      >
        <a
          href="#/devices"
          class="mb-2 flex items-center justify-center gap-3 rounded-xl px-1 py-1 xl:justify-start xl:px-2"
          aria-label="Fluxy"
        >
          <span class="grid size-9 shrink-0 place-items-center">
            <BrandMark />
          </span>
          <span class="hidden min-w-0 flex-col xl:flex">
            <span class="text-[0.95rem] leading-tight font-semibold tracking-[-0.01em]">Fluxy</span>
            <span class="truncate text-meta text-(--fx-spine-muted)">
              {status()?.device_name ?? t("app.lanOnly")}
            </span>
          </span>
        </a>

        <RailNav />
        <RailFooter />
      </aside>
    </Show>
  );
}
