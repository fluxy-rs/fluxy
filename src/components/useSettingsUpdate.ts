import { createSignal } from "solid-js";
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

export type UpdateFailure = { message: string; missingRelease: boolean };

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
    setFailure({ message: reason(cause), missingRelease: isMissingReleaseError(cause) });
    setPhase("error");
  }

  async function check() {
    if (busy()) return;
    setPhase("checking");
    setFailure(null);
    setInfo(null);
    try {
      const found = await checkUpdate();
      if (found) {
        setInfo(found);
        setPhase("available");
      } else {
        setPhase("upToDate");
      }
    } catch (cause) {
      fail(cause);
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

  return { phase, info, progress, failure, restarting, busy, percent, check, install, restart };
}

export type SettingsUpdate = ReturnType<typeof useSettingsUpdate>;
