import type { Setter } from "solid-js";

import {
  setClipboardDetectSensitive as setClipboardDetectSensitiveCommand,
  setClipboardRedactSensitive as setClipboardRedactSensitiveCommand,
} from "../../../api/engine";
import {
  setDebugLogging as setDebugLoggingCommand,
  setNotifications as setNotificationsCommand,
} from "../../../api/settings";
import type { AppSnapshot, SettingsSnapshot } from "../../../bindings";

export interface SettingsCommandDeps {
  setSnapshot: Setter<AppSnapshot | null>;
}

export interface SettingsCommands {
  setNotifications: (enabled: boolean) => Promise<SettingsSnapshot>;
  setDebugLogging: (enabled: boolean) => Promise<SettingsSnapshot>;
  setClipboardDetectSensitive: (enabled: boolean) => Promise<SettingsSnapshot>;
  setClipboardRedactSensitive: (enabled: boolean) => Promise<SettingsSnapshot>;
}

/** Settings that apply at once: the snapshot copy is what the panels read. */
export function createSettingsCommands({ setSnapshot }: SettingsCommandDeps): SettingsCommands {
  const adopt = (settings: SettingsSnapshot) => {
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  };

  return {
    async setNotifications(enabled) {
      return adopt(await setNotificationsCommand(enabled));
    },
    async setDebugLogging(enabled) {
      return adopt(await setDebugLoggingCommand(enabled));
    },
    async setClipboardDetectSensitive(enabled) {
      return adopt(await setClipboardDetectSensitiveCommand(enabled));
    },
    async setClipboardRedactSensitive(enabled) {
      return adopt(await setClipboardRedactSensitiveCommand(enabled));
    },
  };
}
