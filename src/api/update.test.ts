import { listen } from "@tauri-apps/api/event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { commands } from "../bindings";
import { EngineApiError } from "./client";
import {
  checkUpdate,
  needsLegacyStylesheet,
  currentTimeZone,
  installUpdate,
  isMissingReleaseError,
  releasesPageUrl,
  usesGitcodeSource,
  type UpdateProgress,
} from "./update";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("../bindings", () => ({
  commands: {
    checkUpdate: vi.fn(),
    installUpdate: vi.fn(),
    restartApp: vi.fn(),
  },
}));

const GITCODE = "https://gitcode.com/fluxy-rs/fluxy-releases/releases";
const GITHUB = "https://github.com/fluxy-rs/fluxy/releases";

const listenMock = vi.mocked(listen);
const commandsMock = commands as unknown as {
  checkUpdate: ReturnType<typeof vi.fn>;
  installUpdate: ReturnType<typeof vi.fn>;
  restartApp: ReturnType<typeof vi.fn>;
};

const update = {
  version: "0.3.0",
  currentVersion: "0.2.0",
  date: "2026-11-30T00:00:00Z",
  notes: "Fixes and a new settings section.",
};

beforeEach(() => {
  vi.mocked(listenMock).mockReset();
  commandsMock.checkUpdate.mockReset();
  commandsMock.installUpdate.mockReset();
  commandsMock.restartApp.mockReset();
});

describe("update source", () => {
  it("uses GitCode only for Asia/Shanghai", () => {
    expect(usesGitcodeSource("Asia/Shanghai")).toBe(true);
    expect(usesGitcodeSource("Europe/Berlin")).toBe(false);
    expect(usesGitcodeSource("Asia/Chongqing")).toBe(false);
    expect(usesGitcodeSource(null)).toBe(false);
  });

  it("links to the release page that matches the source", () => {
    expect(releasesPageUrl("Asia/Shanghai")).toBe(GITCODE);
    expect(releasesPageUrl("Europe/Berlin")).toBe(GITHUB);
    expect(releasesPageUrl(null)).toBe(GITHUB);
  });

  it("falls back to the browser zone", () => {
    // The default argument goes through Intl, which other machines may report
    // differently; the invariant is that the link follows the same rule.
    const zone = currentTimeZone();
    expect(releasesPageUrl()).toBe(usesGitcodeSource(zone) ? GITCODE : GITHUB);
  });

  it("recognises a repository with no stable release", () => {
    expect(
      isMissingReleaseError(new Error("Could not fetch a valid release JSON from the API")),
    ).toBe(true);
    expect(isMissingReleaseError("Request failed: not valid release JSON")).toBe(true);
    expect(
      isMissingReleaseError(
        new EngineApiError({
          code: "internal",
          code_number: 9001,
          message: "Could not fetch a valid release JSON from the API",
          retryable: false,
        }),
      ),
    ).toBe(true);
    expect(isMissingReleaseError(new Error("network unreachable"))).toBe(false);
    expect(isMissingReleaseError(undefined)).toBe(false);
  });
});

describe("update commands", () => {
  it("unwraps the backend envelope and forwards the zone", async () => {
    commandsMock.checkUpdate.mockResolvedValueOnce({ status: "ok", data: update });

    await expect(checkUpdate()).resolves.toEqual(update);
    expect(commandsMock.checkUpdate).toHaveBeenCalledWith(
      currentTimeZone(),
      needsLegacyStylesheet(),
    );
  });

  it("forwards progress and unsubscribes after a successful install", async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValueOnce(unlisten);
    commandsMock.installUpdate.mockResolvedValueOnce({ status: "ok", data: null });
    const seen: UpdateProgress[] = [];

    await installUpdate((progress) => seen.push(progress));

    expect(listenMock).toHaveBeenCalledWith("update-progress", expect.any(Function));
    const handler = listenMock.mock.calls[0]?.[1] as (event: { payload: UpdateProgress }) => void;
    handler({ payload: { downloaded: 5, total: 10, percent: 50 } });
    expect(seen).toEqual([{ downloaded: 5, total: 10, percent: 50 }]);
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("unsubscribes and rethrows when the install fails", async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValueOnce(unlisten);
    commandsMock.installUpdate.mockResolvedValueOnce({
      status: "error",
      error: { code: "internal", message: "download failed", retryable: false },
    });

    await expect(installUpdate(() => {})).rejects.toMatchObject({
      code: "internal",
      originalMessage: "download failed",
    });
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("rethrows a rejected install from a direct command", async () => {
    const unlisten = vi.fn();
    listenMock.mockResolvedValueOnce(unlisten);
    commandsMock.installUpdate.mockRejectedValueOnce(new Error("boom"));

    await expect(installUpdate(() => {})).rejects.toThrow("boom");
    expect(unlisten).toHaveBeenCalledTimes(1);
  });
});
