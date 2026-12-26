import { beforeEach, describe, expect, it, vi } from "vitest";
import { commands } from "../bindings";
import { EngineApiError } from "./client";
import { openExternal } from "./external";

vi.mock("../bindings", () => ({
  commands: { openExternal: vi.fn() },
}));

const openExternalMock = vi.mocked(commands.openExternal);

describe("openExternal", () => {
  beforeEach(() => openExternalMock.mockReset());

  it("uses EngineApiError so a backend code gets its localized message", async () => {
    openExternalMock.mockResolvedValueOnce({
      status: "error",
      error: {
        code: "internal",
        code_number: 5001,
        message: "could not launch the browser",
        retryable: false,
      },
    });
    const failure = await openExternal("https://example.com").catch((cause) => cause);
    expect(failure).toBeInstanceOf(EngineApiError);
    expect(failure.code).toBe("internal");
    expect(failure.originalMessage).toBe("could not launch the browser");
  });
});
