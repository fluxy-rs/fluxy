import type { Setter } from "solid-js";

import {
  appLogTail as appLogTailCommand,
  localNetworkGranted as localNetworkGrantedCommand,
  openLogDir as openLogDirCommand,
  pickReceiveDir as pickReceiveDirCommand,
  removeTrust as removeTrustCommand,
  rotateIdentity,
  setAutoAccept as setAutoAcceptCommand,
  setAutoClipboard as setAutoClipboardCommand,
  setAutostart as setAutostartCommand,
  setChromeColor as setChromeColorCommand,
  setDeviceAutoAccept as setDeviceAutoAcceptCommand,
  setDeviceName as setDeviceNameCommand,
  setIpPreference as setIpPreferenceCommand,
  setNetworkSelection as setNetworkSelectionCommand,
  setReceiveDir as setReceiveDirCommand,
  systemInsets as systemInsetsCommand,
} from "../../../api/engine";
import type {
  AppSnapshot,
  DeviceAutoAccept,
  EngineStatusView,
  NetworkStatusView,
  SettingsSnapshot,
  SystemInsets,
} from "../../../bindings";

export interface DeviceCommandsDeps {
  setSnapshot: Setter<AppSnapshot | null>;
  refresh: () => Promise<void>;
}

export interface DeviceCommands {
  rotate: () => Promise<EngineStatusView>;
  removeTrust: (deviceId: string) => Promise<void>;
  setDeviceAutoAccept: (deviceId: string, policy: DeviceAutoAccept) => Promise<void>;
  setDeviceName: (name: string) => Promise<SettingsSnapshot>;
  setChromeColor: (color: string) => Promise<void>;
  systemInsets: () => Promise<SystemInsets>;
  appLogTail: (limit?: number) => Promise<string[]>;
  openLogDir: () => Promise<void>;
  localNetworkGranted: () => Promise<boolean>;
  setReceiveDir: (directory: string | null) => Promise<SettingsSnapshot>;
  pickReceiveDir: (title: string | null) => Promise<string | null>;
  setAutoAccept: (enabled: boolean) => Promise<SettingsSnapshot>;
  setAutoClipboard: (enabled: boolean) => Promise<SettingsSnapshot>;
  setAutostart: (enabled: boolean) => Promise<SettingsSnapshot>;
  setNetworkSelection: (
    mode: "auto" | "manual",
    interfaceId: string | null,
    address: string | null,
  ) => Promise<NetworkStatusView>;
  setIpPreference: (preference: "ipv4" | "ipv6") => Promise<NetworkStatusView>;
}

/** Device, network and settings commands: the ones that write the snapshot. */
export function createDeviceCommands({ setSnapshot, refresh }: DeviceCommandsDeps): DeviceCommands {
  const adoptSettings = (settings: SettingsSnapshot) => {
    setSnapshot((previous) => (previous ? { ...previous, settings } : previous));
    return settings;
  };

  return {
    async rotate() {
      const status = await rotateIdentity();
      await refresh();
      return status;
    },
    async removeTrust(deviceId) {
      await removeTrustCommand(deviceId);
      await refresh();
    },
    async setDeviceAutoAccept(deviceId, policy) {
      await setDeviceAutoAcceptCommand(deviceId, policy);
      await refresh();
    },
    async setDeviceName(name) {
      return adoptSettings(await setDeviceNameCommand(name));
    },
    setChromeColor: (color) => setChromeColorCommand(color),
    systemInsets: () => systemInsetsCommand(),
    appLogTail: (limit) => appLogTailCommand(limit),
    openLogDir: () => openLogDirCommand(),
    localNetworkGranted: () => localNetworkGrantedCommand(),
    async setReceiveDir(directory) {
      return adoptSettings(await setReceiveDirCommand(directory));
    },
    pickReceiveDir: (title) => pickReceiveDirCommand(title),
    async setAutoAccept(enabled) {
      return adoptSettings(await setAutoAcceptCommand(enabled));
    },
    async setAutoClipboard(enabled) {
      return adoptSettings(await setAutoClipboardCommand(enabled));
    },
    async setAutostart(enabled) {
      return adoptSettings(await setAutostartCommand(enabled));
    },
    async setNetworkSelection(mode, interfaceId, address) {
      const view = await setNetworkSelectionCommand(mode, interfaceId, address);
      // Show the new selection immediately; the rebind that follows publishes
      // its own state through the snapshot.
      setSnapshot((previous) => (previous ? { ...previous, network: view } : previous));
      await refresh();
      return view;
    },
    async setIpPreference(preference) {
      const view = await setIpPreferenceCommand(preference);
      setSnapshot((previous) => (previous ? { ...previous, network: view } : previous));
      await refresh();
      return view;
    },
  };
}
