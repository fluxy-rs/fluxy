import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { commands, type IpcError } from "../bindings";
import { EngineApiError } from "./client";

/** One update the backend found, as returned by `check_update`. */
export type UpdateInfo = {
  version: string;
  currentVersion: string;
  date: string | null;
  notes: string | null;
};

/** One `update-progress` event while a download is running. */
export type UpdateProgress = {
  downloaded: number;
  total: number | null;
  percent: number | null;
};

const GITCODE_RELEASES = "https://gitcode.com/fluxy-rs/fluxy-releases/releases";
const GITHUB_RELEASES = "https://github.com/fluxy-rs/fluxy/releases";

/**
 * Does this WebView need the legacy APK?
 *
 * The release ships two Android builds: the normal one, and one whose
 * stylesheet was rewritten for engines that never update (the car head unit
 * runs Chrome 95). Individual `translate` arrived in Chrome 104, and it is the
 * property the centring relies on, so its absence is the test.
 */
export function needsLegacyStylesheet(): boolean {
  try {
    return !CSS.supports("translate", "0 0");
  } catch {
    return false;
  }
}

/** The browser's zone, or null when the environment refuses to report one. */
export function currentTimeZone(): string | null {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || null;
  } catch {
    return null;
  }
}

/**
 * The backend picks the GitCode download host exactly for Asia/Shanghai, so the
 * link has to use the same rule: pointing at GitHub while the app downloads
 * from GitCode would send the user to a build it will never install. Update
 * detection itself reads the GitCode release index for every region.
 */
export function usesGitcodeSource(timeZone: string | null = currentTimeZone()): boolean {
  return timeZone === "Asia/Shanghai";
}

export function releasesPageUrl(timeZone: string | null = currentTimeZone()): string {
  return usesGitcodeSource(timeZone) ? GITCODE_RELEASES : GITHUB_RELEASES;
}

/**
 * Unwrap a fallible command through the same EngineApiError as the main bridge,
 * so update failures also get the code-based localized message. The original
 * backend text remains available for `isMissingReleaseError`.
 */
function unwrap<T>(result: { status: "ok"; data: T } | { status: "error"; error: IpcError }): T {
  if (result.status === "error") {
    throw new EngineApiError(result.error);
  }
  return result.data;
}

/**
 * Check for a newer release. The time zone travels with the call because the
 * backend owns the source choice, and it has to be the same value the release
 * link uses.
 */
export async function checkUpdate(): Promise<UpdateInfo | null> {
  return unwrap(await commands.checkUpdate(currentTimeZone(), needsLegacyStylesheet()));
}

/**
 * Download and install, forwarding progress events until the command settles.
 *
 * The listener lives only as long as this call: progress that arrives after the
 * update finished would update a bar that no longer exists, and it has to be
 * removed even when the install fails.
 *
 * On Android the backend returns the APK it verified; the system installer is
 * the only thing allowed to replace a package, so the file is opened through
 * the mobile plugin, which already knows how to hand an APK to it.
 */
export async function installUpdate(onProgress: (progress: UpdateProgress) => void): Promise<void> {
  let unlisten: UnlistenFn | undefined;
  try {
    unlisten = await listen<UpdateProgress>("update-progress", (event) =>
      onProgress(event.payload),
    );
    const apk = unwrap(await commands.installUpdate());
    if (apk) {
      await invoke("plugin:fluxy-mobile|open_file", { path: apk });
    }
  } finally {
    unlisten?.();
  }
}

export async function restartApp(): Promise<void> {
  await commands.restartApp();
}

const MISSING_RELEASE = /valid release JSON/i;

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message ?? "");
  }
  return "";
}

/**
 * GitHub answers a repository without a stable release with wording about
 * "valid release JSON". That is the normal state before a first release, not a
 * failure worth alarming a user about, so callers can soften the message.
 */
export function isMissingReleaseError(error: unknown): boolean {
  if (error instanceof EngineApiError) return MISSING_RELEASE.test(error.originalMessage);
  return MISSING_RELEASE.test(errorMessage(error));
}
