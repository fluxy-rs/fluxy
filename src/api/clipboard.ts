import { commands, type ClipboardReportInfo, type SettingsSnapshot } from "../bindings";
import { unwrap } from "./client";

/**
 * Turn sensitive-content detection and preview masking on or off. Off restores
 * plain previews and stops false-positive report recording.
 */
export async function setClipboardDetectSensitive(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setClipboardDetectSensitive(enabled));
}

/**
 * Redact sensitive spans from the transmitted payload as well. Off by default
 * and ignored while detection is off.
 */
export async function setClipboardRedactSensitive(enabled: boolean): Promise<SettingsSnapshot> {
  return unwrap(await commands.setClipboardRedactSensitive(enabled));
}

/** Where the local false-positive report file lives and how many entries it has. */
export async function clipboardReportsInfo(): Promise<ClipboardReportInfo> {
  return unwrap(await commands.clipboardReportsInfo());
}

/** Append one user-reported false positive for the named share. */
export async function reportClipboardFalsePositive(offerId: string): Promise<ClipboardReportInfo> {
  return unwrap(await commands.clipboardReportFalsePositive(offerId));
}

/** Remove the local false-positive report file. */
export async function clearClipboardReports(): Promise<ClipboardReportInfo> {
  return unwrap(await commands.clipboardReportsClear());
}

/** Open the local report file in a text editor (desktop only). */
export async function openClipboardReports(): Promise<void> {
  unwrap(await commands.openClipboardReports());
}
