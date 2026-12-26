import tailwind from "@tailwindcss/vite";
import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
import { execFileSync } from "node:child_process";
const host = process.env.TAURI_DEV_HOST;

// Tauri does not add devCsp to a page loaded from devUrl; Vite must serve the
// same policy as a real response header instead.
const devCsp =
  "default-src 'self'; connect-src 'self' ipc: http://ipc.localhost http://localhost:8563 ws://localhost:8563 ws://localhost:8564 ws://*:8564; img-src 'self' asset: http://asset.localhost data:; style-src 'self' 'unsafe-inline'; font-src 'self' data:; script-src 'self' 'unsafe-inline' http://localhost:8563; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";

/// Identifies the build that is actually running.
///
/// Every APK here carries the same semver, so "did the device get the new one"
/// could only be answered by guessing. This pairs the commit with the minute it
/// was compiled, and the environment card shows it.
function buildId(): string {
  const commit = (() => {
    try {
      return execFileSync("git", ["rev-parse", "--short", "HEAD"], { encoding: "utf8" }).trim();
    } catch {
      return "unknown";
    }
  })();
  const stamp = new Date().toISOString().slice(0, 16).replace("T", " ");
  const variant = process.env.FLUXY_LEGACY_CSS === "1" ? " legacy css" : "";
  return `${commit} @ ${stamp}${variant}`;
}

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [solid(), tailwind()],

  // Solid must resolve to exactly one copy. `@neut/ui` is a linked package that
  // carries its own node_modules with its own solid-js; without dedupe a second
  // copy would load and every signal would come from a different runtime, which
  // fails silently (no error, no reactivity).
  resolve: { dedupe: ["solid-js", "@solidjs/web"] },

  define: { __BUILD_ID__: JSON.stringify(buildId()) },

  // Deliberately no optimizeDeps entry for @lucide/solid. Its `solid` export
  // condition points at the unconverted .jsx tree - one module per icon,
  // 2313 of them - so Vite answered "Cannot optimize dependency" and then
  // crawled the whole tree on every start: tens of seconds of CPU with every
  // module request waiting behind it. Imports go to `@lucide/solid/icons/<x>`
  // instead, which resolves to the one icon that file uses.

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 8563,
    strictPort: true,
    headers: { "Content-Security-Policy": devCsp },
    // Bind every interface: the phone loads this server over the LAN through
    // `devUrl`, and with the default the listener is localhost-only.
    host: host || "0.0.0.0",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 8564,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`, and the two directories
      // that dwarf the source tree: cargo writes tens of thousands of files to
      // `target/`, and watching them costs a recursive scan at startup plus an
      // event storm on every build.
      ignored: ["**/src-tauri/**", "**/target/**", "**/dist/**", "**/.tmp/**"],
    },
  },
}));
