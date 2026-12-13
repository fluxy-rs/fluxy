import { render, screen } from "@solidjs/testing-library";
import { flush } from "solid-js";
import type { JSX } from "@solidjs/web";
import { I18nProvider } from "../i18n";
import type { EngineContextValue } from "../state/engine";
import { MockEngineProvider } from "./mock-engine";

export function renderWithEngine(ui: () => JSX.Element, engine: EngineContextValue) {
  const result = render(() => (
    <I18nProvider>
      <MockEngineProvider engine={engine}>{ui()}</MockEngineProvider>
    </I18nProvider>
  ));
  // render() flushes once; this catches writes queued during mount.
  flush();
  return result;
}

/**
 * Let `onSettled` (the old `onMount`) and ref callbacks run before interacting:
 * they land in the settle phase, one microtask after render.
 */
export async function settle() {
  await Promise.resolve();
  await Promise.resolve();
  flush();
}

/**
 * The visible half of an @neut/ui Checkbox.
 *
 * The component renders the real control as a `span[role=checkbox]` and keeps a
 * native `input[type=checkbox]` beside it, `sr-only` and `inert`, so a label or
 * a programmatic click still toggles it. Since neut 0.1.2 that input is inert
 * rather than `aria-hidden` - `aria-hidden` plus a focus call is what Chrome
 * refuses with "Blocked aria-hidden on an element because its descendant
 * retained focus" - and jsdom does not implement the inert a11y exclusion, so
 * `getByRole("checkbox")` now matches two elements. The browser still exposes
 * only the span, which is also the one carrying the accessible name.
 */
export function visibleCheckbox(): HTMLElement {
  const found = screen.getAllByRole("checkbox").find((el) => el.tagName !== "INPUT");
  if (!found) throw new Error("no visible checkbox found");
  return found;
}
