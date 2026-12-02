import { render } from "@solidjs/testing-library";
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
