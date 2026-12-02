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
        inline: ["@lucide/solid"],
      },
    },
  },
});
