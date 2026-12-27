import { describe, expect, it } from "vitest";
import { catalogs } from "../../i18n";
import { makeMessage } from "../../test/fixtures";
import { errorLabel } from "./ChatWorkspace.utils";

const t = (key: string) => catalogs["zh-CN"][key] ?? key;

describe("errorLabel", () => {
  it("localizes an unknown-to-the-switch failure code through error.code translations", () => {
    const message = makeMessage({
      state: "failed",
      error_code: "peer_offline",
      error_message: "device is not currently reachable on the LAN",
      retryable: true,
    });
    expect(errorLabel(message, t)).toBe(catalogs["zh-CN"]["error.code.peer_offline"]);
  });

  it("falls back to the backend message only when no code translation exists", () => {
    const message = makeMessage({
      state: "failed",
      error_code: "future_code",
      error_message: "future reason",
    });
    expect(errorLabel(message, t)).toBe("future reason");
  });
});
