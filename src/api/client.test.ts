import { describe, expect, it } from "vitest";
import { EngineApiError } from "./client";
import { translateCurrent } from "../i18n";
import { toFailure } from "../state/engine/failure";

describe("EngineApiError localization", () => {
  it("translates a known backend code centrally and keeps the original message as detail", () => {
    const error = new EngineApiError({
      code: "disk_full",
      code_number: 3004,
      message: "not enough free space: 10 bytes needed",
      retryable: true,
    });
    expect(error.message).toBe(translateCurrent("error.code.disk_full"));
    expect(error.originalMessage).toBe("not enough free space: 10 bytes needed");
    expect(toFailure(error).detail).toBe(error.originalMessage);
  });

  it("falls back to the original message for an unknown code", () => {
    const error = new EngineApiError({
      code: "future_error",
      code_number: 9999,
      message: "future failure",
      retryable: false,
    });
    expect(error.message).toBe("future failure");
  });
});
