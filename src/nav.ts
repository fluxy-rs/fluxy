import type { Component } from "solid-js";
import { Activity, Clipboard, Folder, FolderInput, Info, Network, Settings } from "./lib/icons";

export type NavIcon = Component<{ size?: number; class?: string }>;

export type NavItem = {
  href: string;
  key: string;
  /** Matched against the current path; the item owns everything below it. */
  prefix: string;
  icon: NavIcon;
  /** The one-line reason to go there, used as the tooltip. */
  hint: string;
};

/**
 * Three destinations, one per question a person actually asks.
 *
 * There is no separate "messages" and no separate "transfers", because both
 * are the conversation: pick the device you are talking to and everything you
 * have said to it - text, files, folders, clipboard notes - is in one stream.
 * Splitting them into their own sections is what a file-sync tool does, and it
 * makes a person reassemble an exchange they never saw split.
 *
 * - Devices: who is here, and the conversation with the one that is selected.
 * - Clipboard: the channel that has no conversation - what was copied, and
 *   which devices may take it.
 * - Settings: how this device behaves, and the diagnostics for when it does not.
 */
export const navItems: NavItem[] = [
  {
    href: "/devices",
    prefix: "/devices",
    key: "nav.devices",
    icon: FolderInput,
    hint: "nav.devicesHint",
  },
  {
    href: "/clipboard",
    prefix: "/clipboard",
    key: "nav.clipboard",
    icon: Clipboard,
    hint: "nav.clipboardHint",
  },
  {
    href: "/settings",
    prefix: "/settings",
    key: "nav.settings",
    icon: Settings,
    hint: "nav.settingsHint",
  },
];

export type SettingsSection = {
  href: string;
  key: string;
  /** One line saying what decisions live there, so the label is not a riddle. */
  hint: string;
  icon: NavIcon;
};

/** The settings section list: one screen per group of decisions. */
export const settingsSections: SettingsSection[] = [
  {
    href: "/settings/general",
    key: "settings.navGeneral",
    hint: "settings.navGeneralHint",
    icon: Settings,
  },
  {
    href: "/settings/connection",
    key: "settings.navConnection",
    hint: "settings.navConnectionHint",
    icon: Network,
  },
  {
    href: "/settings/files",
    key: "settings.navFiles",
    hint: "settings.navFilesHint",
    icon: Folder,
  },
  {
    href: "/settings/diagnostics",
    key: "settings.navDiagnostics",
    hint: "settings.navDiagnosticsHint",
    icon: Activity,
  },
  {
    href: "/settings/about",
    key: "settings.navAbout",
    hint: "settings.navAboutHint",
    icon: Info,
  },
];

/**
 * `/` (fresh start) and the legacy chat/transfer aliases all render the devices
 * page. Without this mapping the first screen had no current navigation item.
 */
export function isActivePath(current: string, prefix: string): boolean {
  if (prefix === "/devices" && isDevicesAlias(current)) return true;
  return current === prefix || current.startsWith(`${prefix}/`);
}

function isDevicesAlias(current: string): boolean {
  return (
    current === "/" ||
    current === "/transfers" ||
    current === "/chat" ||
    current.startsWith("/chat/")
  );
}

/** Which settings screen a path belongs to, ignoring any selected sub-row. */
export function settingsSectionAt(pathname: string): SettingsSection {
  const found = [...settingsSections]
    .sort((a, b) => b.href.length - a.href.length)
    .find((section) => isActivePath(pathname, section.href));
  return found ?? settingsSections[0];
}
