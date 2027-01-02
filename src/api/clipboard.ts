import {
  commands,
  type ClipboardCustomRule,
  type ClipboardManualMark,
  type ClipboardReportInfo,
  type ClipboardShareView,
  type SettingsSnapshot,
} from "../bindings";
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

/**
 * Enable the opt-in low-confidence high-entropy heuristic. Off by default and
 * ignored while detection is off.
 */
export async function setClipboardHighEntropyDetection(
  enabled: boolean,
): Promise<SettingsSnapshot> {
  return unwrap(await commands.setClipboardHighEntropyDetection(enabled));
}

/** The saved user-defined clipboard detection rules, in stored order. */
export async function clipboardRulesList(): Promise<ClipboardCustomRule[]> {
  return unwrap(await commands.clipboardRulesList());
}

/**
 * Validate and persist the complete rule list. Empty or duplicate ids are
 * filled in and names trimmed by the backend; the normalized list comes back.
 */
export async function clipboardRulesSave(
  rules: ClipboardCustomRule[],
): Promise<ClipboardCustomRule[]> {
  return unwrap(await commands.clipboardRulesSave(rules));
}

/**
 * Parse a rule file (versioned envelope or bare array) and replace the saved
 * list with it. Invalid input rejects with the backend's detailed message.
 */
export async function clipboardRulesImport(json: string): Promise<ClipboardCustomRule[]> {
  return unwrap(await commands.clipboardRulesImport(json));
}

/** The saved rules as a pretty-printed versioned JSON envelope. */
export async function clipboardRulesExport(): Promise<string> {
  return unwrap(await commands.clipboardRulesExport());
}

/**
 * Copy the exported rule JSON to the system clipboard through the backend.
 * The backend claims the digest so Auto send clipboard does not offer this
 * app-generated copy to peers; it also avoids WebView clipboard permission
 * differences. Returns the same JSON the export dialog displayed.
 */
export async function clipboardRulesCopy(): Promise<void> {
  unwrap(await commands.clipboardRulesCopy());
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

/**
 * Mark the text currently on the clipboard as sensitive or not sensitive for
 * this session. The mark is keyed by content digest, so it follows that exact
 * text and not a later replacement.
 */
export async function markClipboardCurrent(mark: ClipboardManualMark): Promise<void> {
  unwrap(await commands.clipboardMarkCurrent(mark));
}

/** Override one retained share's sensitivity locally and return the updated share. */
export async function markClipboardShare(
  offerId: string,
  mark: ClipboardManualMark,
): Promise<ClipboardShareView> {
  return unwrap(await commands.clipboardMarkShare(offerId, mark));
}
