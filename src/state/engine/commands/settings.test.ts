import type { Setter } from "solid-js";
import { describe, expect, it, vi } from "vitest";

import type { AppSnapshot, SettingsSnapshot } from "../../../bindings";
import { makeSettings, makeSnapshot } from "../../../test/fixtures";

vi.mock("../../../api/settings", () => ({
  setNotifications: vi.fn(
    async (): Promise<SettingsSnapshot> => makeSettings({ notifications: false }),
  ),
  setDebugLogging: vi.fn(
    async (): Promise<SettingsSnapshot> => makeSettings({ debug_logging: true }),
  ),
}));

vi.mock("../../../api/engine", () => ({
  setClipboardDetectSensitive: vi.fn(
    async (): Promise<SettingsSnapshot> => makeSettings({ clipboard_detect_sensitive: false }),
  ),
  setClipboardRedactSensitive: vi.fn(
    async (): Promise<SettingsSnapshot> => makeSettings({ clipboard_redact_sensitive: true }),
  ),
}));

import { createSettingsCommands } from "./settings";

function applyUpdate(
  setSnapshot: ReturnType<typeof vi.fn>,
  previous: AppSnapshot | null,
): AppSnapshot | null {
  const update = setSnapshot.mock.calls[0][0] as (value: AppSnapshot | null) => AppSnapshot | null;
  return update(previous);
}

describe("createSettingsCommands", () => {
  it("adopts the returned settings into the snapshot", async () => {
    const setSnapshot = vi.fn();
    const commands = createSettingsCommands({
      setSnapshot: setSnapshot as unknown as Setter<AppSnapshot | null>,
    });

    const settings = await commands.setDebugLogging(true);

    expect(settings.debug_logging).toBe(true);
    const next = applyUpdate(setSnapshot, makeSnapshot());
    expect(next?.settings).toBe(settings);
  });

  it("keeps a missing snapshot missing", async () => {
    const setSnapshot = vi.fn();
    const commands = createSettingsCommands({
      setSnapshot: setSnapshot as unknown as Setter<AppSnapshot | null>,
    });

    await commands.setNotifications(false);

    expect(applyUpdate(setSnapshot, null)).toBeNull();
  });

  it("adopts the returned settings for the sensitive clipboard switches", async () => {
    const setSnapshot = vi.fn();
    const commands = createSettingsCommands({
      setSnapshot: setSnapshot as unknown as Setter<AppSnapshot | null>,
    });

    const detected = await commands.setClipboardDetectSensitive(false);

    expect(detected.clipboard_detect_sensitive).toBe(false);
    expect(applyUpdate(setSnapshot, makeSnapshot())?.settings).toBe(detected);

    setSnapshot.mockClear();
    const redacted = await commands.setClipboardRedactSensitive(true);

    expect(redacted.clipboard_redact_sensitive).toBe(true);
    expect(applyUpdate(setSnapshot, makeSnapshot())?.settings).toBe(redacted);
  });
});
