import { describe, expect, it } from "vitest";
// The plugin's command list is the source of truth for the names the WebView
// has to invoke. Reading it here is what keeps a rename from silently turning
// a shipped action into a rejected promise that nobody sees: both the Android
// notification deep link and the APK install were broken exactly that way.
import pluginSource from "../../plugins/tauri-plugin-fluxy-mobile/src/lib.rs?raw";
import capabilitySource from "../../src-tauri/capabilities/default.json?raw";

/** Every command the mobile plugin registers with Tauri. */
function registeredCommands(): Set<string> {
  const start = pluginSource.indexOf("generate_handler![");
  const end = pluginSource.indexOf("]", start);
  expect(start, "the plugin must register a handler list").toBeGreaterThan(0);
  expect(end).toBeGreaterThan(start);
  return new Set(
    pluginSource
      .slice(start + "generate_handler![".length, end)
      .split(",")
      .map((name) => name.trim())
      .filter(Boolean),
  );
}

/** Every plugin command the API layer invokes, as written in the source. */
function invokedCommands(sources: Record<string, string>): { file: string; command: string }[] {
  const invoked: { file: string; command: string }[] = [];
  for (const [file, source] of Object.entries(sources)) {
    for (const match of source.matchAll(/plugin:fluxy-mobile\|([A-Za-z0-9_]+)/g)) {
      invoked.push({ file, command: match[1] });
    }
  }
  return invoked;
}

describe("mobile plugin contract", () => {
  it("only invokes commands the plugin registers", () => {
    const sources = import.meta.glob("./*.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const invoked = invokedCommands(sources);
    expect(invoked.length, "the scan should find the bridge calls").toBeGreaterThan(0);

    const registered = registeredCommands();
    const missing = invoked.filter((entry) => !registered.has(entry.command));
    expect(missing, "these calls would reject with command-not-found at runtime").toEqual([]);
  });

  it("grants only the mobile commands the WebView actually invokes", () => {
    const sources = import.meta.glob("./*.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const invoked = new Set(
      invokedCommands(sources).map((entry) => entry.command.replace(/_/g, "-")),
    );
    const permissions = (JSON.parse(capabilitySource).permissions as string[]).filter((item) =>
      item.startsWith("fluxy-mobile:"),
    );

    expect(permissions).not.toContain("fluxy-mobile:default");
    expect(permissions.some((item) => item.includes("secret"))).toBe(false);
    for (const command of invoked) {
      expect(permissions).toContain(`fluxy-mobile:allow-${command}`);
    }
  });
});
