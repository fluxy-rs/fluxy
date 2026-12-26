import { createSignal } from "solid-js";
import { EngineApiError } from "../api/client";
import {
  checkUpdate,
  installUpdate,
  isMissingReleaseError,
  restartApp,
  type UpdateInfo,
  type UpdateProgress,
} from "../api/update";

export type UpdatePhase =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "installed"
  | "error";

export type UpdateFailure = {
  code?: string;
  message: string;
  detail?: string;
  missingRelease: boolean;
};

function clampPercent(value: number): number {
  return Math.max(0, Math.min(100, Math.round(value)));
}

/** The update section's state and the three calls it can make. */
export function useSettingsUpdate() {
  const [phase, setPhase] = createSignal<UpdatePhase>("idle");
  const [info, setInfo] = createSignal<UpdateInfo | null>(null);
  const [progress, setProgress] = createSignal<UpdateProgress | null>(null);
  const [failure, setFailure] = createSignal<UpdateFailure | null>(null);
  const [restarting, setRestarting] = createSignal(false);
  const [dismissed, setDismissed] = createSignal(false);

  const busy = () => phase() === "checking" || phase() === "downloading" || restarting();

  // The backend sends percent when it already knows the size; until then a
  // total and a byte count are enough to compute it here.
  const percent = () => {
    const value = progress();
    if (!value) return null;
    if (value.percent !== null) return clampPercent(value.percent);
    if (!value.total || value.total <= 0) return null;
    return clampPercent((value.downloaded / value.total) * 100);
  };

  function reason(cause: unknown): string {
    return cause instanceof Error ? cause.message : String(cause);
  }

  function fail(cause: unknown) {
    setFailure({
      code: cause instanceof EngineApiError ? cause.code : undefined,
      message: reason(cause),
      detail:
        cause instanceof EngineApiError && cause.originalMessage !== cause.message
          ? cause.originalMessage
          : undefined,
      missingRelease: isMissingReleaseError(cause),
    });
    setPhase("error");
  }

  /// Check for an update.
  ///
  /// `background` is the launch check: it must not flash the settings
  /// section into "checking", and a failure there is not the user's business
  /// - the manual check reports errors, the silent one does not.
  async function check(options: { background?: boolean } = {}) {
    if (busy()) return info();
    if (!options.background) {
      setPhase("checking");
      setFailure(null);
      setInfo(null);
    }
    try {
      const found = await checkUpdate();
      if (found) {
        setInfo(found);
        setPhase("available");
        setDismissed(false);
      } else if (!options.background) {
        setPhase("upToDate");
      }
      return found;
    } catch (cause) {
      if (!options.background) fail(cause);
      return null;
    }
  }

  async function install() {
    if (busy() || !info()) return;
    setPhase("downloading");
    setProgress(null);
    setFailure(null);
    try {
      await installUpdate(setProgress);
      setProgress(null);
      setPhase("installed");
    } catch (cause) {
      fail(cause);
    }
  }

  /// Hide the banner without forgetting that the release exists.
  ///
  /// Dismissal only hides the strip: the settings panel still offers the
  /// download, and a check for a newer version brings the strip back, which is
  /// what a dismissal is supposed to mean.
  async function dismiss() {
    setDismissed(true);
  }

  async function restart() {
    if (busy()) return;
    setRestarting(true);
    setFailure(null);
    try {
      await restartApp();
    } catch (cause) {
      fail(cause);
    } finally {
      setRestarting(false);
    }
  }

  return {
    phase,
    info,
    progress,
    failure,
    restarting,
    dismissed,
    busy,
    percent,
    check,
    install,
    restart,
    dismiss,
  };
}

export type SettingsUpdate = ReturnType<typeof useSettingsUpdate>;
