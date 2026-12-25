import { createSignal, onSettled } from "solid-js";

/**
 * The window's shape, as three answers rather than one.
 *
 * A single "compact" flag cannot describe a car head unit: Android on a 1280 px
 * landscape screen has room for a list and a pane, no room for a 260 px rail on
 * top of that, and a height that makes a vertical toolbar plausible. So the
 * shell asks three questions and composes them:
 *
 * - `rail`: is there room for a labelled spine beside the content? Below this
 *   the destinations become a horizontal strip above the list.
 * - `pane`: is there room for a list and a detail pane side by side? Below
 *   this the detail replaces the list, which is what a phone does.
 * - `short`: is the window too short to spend height on chrome? A head unit
 *   and a phone in landscape both answer yes.
 */
export type WindowShape = {
  rail: boolean;
  pane: boolean;
  short: boolean;
};

const RAIL_QUERY = "(min-width: 900px) and (min-height: 520px)";
// Must move together with the `lg:` classes in Workspace: they are what turns
// the two panes from a column into a row. Tailwind defines lg as 64rem (1024px
// at the default root size); keeping the query in rem leaves both in step when
// the browser's default font size is larger. At 760px the flag said "two panes
// fit" while the CSS was still stacking them - every settings and device screen
// between 760 and 1023px showed the list and could not show its detail.
// Width only, like `lg:`: a short but wide window has room for both panes.
const PANE_QUERY = "(min-width: 64rem)";
const SHORT_QUERY = "(max-height: 560px)";

function matches(query: string): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return false;
  return window.matchMedia(query).matches;
}

function read(): WindowShape {
  return {
    rail: matches(RAIL_QUERY),
    pane: matches(PANE_QUERY),
    short: matches(SHORT_QUERY),
  };
}

/**
 * Every shape signal the shell and its pages share.
 *
 * One set of media queries, one set of listeners: pages used to each create
 * their own `matchMedia`, which meant a resize walked every subscriber and two
 * components could disagree for a frame about whether the window is compact.
 */
export function createWindowShape() {
  const [shape, setShape] = createSignal<WindowShape>(read());

  onSettled(() => {
    const queries = [RAIL_QUERY, PANE_QUERY, SHORT_QUERY].map((query) => window.matchMedia(query));
    const update = () => setShape(read());
    for (const query of queries) query.addEventListener("change", update);
    return () => {
      for (const query of queries) query.removeEventListener("change", update);
    };
  });

  return shape;
}

/**
 * Whether the window is too small for a list beside its detail.
 *
 * Kept as its own hook because the pages that ask are not all inside the shell
 * in tests, and a page that only needs this question should not subscribe to
 * the other two.
 */
export function createCompact() {
  const [compact, setCompact] = createSignal(
    typeof window === "undefined" ? false : !matches(PANE_QUERY),
  );

  onSettled(() => {
    const media = window.matchMedia(PANE_QUERY);
    const update = () => setCompact(!media.matches);
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  });

  return compact;
}
