import { defineConfig } from "vitest/config";
import solid from "@solidjs/vite-plugin";

export default defineConfig({
  plugins: [solid({ refresh: false })],
  // vite.config.ts injects this; the tests do not run through it.
  define: { __BUILD_ID__: JSON.stringify("test") },
  // No hand-written conditions: @solidjs/vite-plugin 3.0.1 injects "solid",
  // "browser" and "development" for a jsdom test run itself. Writing them here
  // would replace Vite's default "module" condition. dedupe stays because
  // @neut/ui is a symlinked package with its own node_modules - a second copy
  // of Solid would give every signal a different runtime.
  //
  // Do not bring back an SSR-build redirect here. v0.1.0 briefly published a
  // "node" export condition pointing at dist/server, and Vitest's SSR pipeline
  // picked it, so jsdom got components that render ssrElement markup and every
  // suite that touched @neut/ui silently rendered nothing. Upstream reverted
  // that packaging (neut a92f317e); if it returns, fix it there rather than
  // teaching this config about a build the package does not publish.
  resolve: {
    dedupe: ["solid-js", "@solidjs/web", "@solidjs/signals"],
  },
  test: {
    environment: "jsdom",
    // @neut/ui moves focus with requestAnimationFrame; jsdom only provides it
    // when pretendToBeVisual is on.
    environmentOptions: { jsdom: { pretendToBeVisual: true } },
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    clearMocks: true,
    restoreMocks: true,
    server: {
      deps: {
        // lucide ships one module per icon behind a barrel; inlining keeps the
        // transform inside Vite instead of a per-module CJS interop round trip.
        inline: ["@lucide/solid"],
      },
    },
  },
});
