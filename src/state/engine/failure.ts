import { EngineApiError } from "../../api/engine";
import type { EngineFailure } from "./types";

/** Translate whatever a command threw into the shape the UI renders. */
export function toFailure(cause: unknown): EngineFailure {
  if (cause instanceof EngineApiError) {
    return {
      code: cause.code,
      message: cause.message,
      detail: cause.originalMessage === cause.message ? undefined : cause.originalMessage,
      retryable: cause.retryable,
    };
  }
  if (cause instanceof Error) {
    return { code: "unknown", message: cause.message };
  }
  return { code: "unknown", message: String(cause) };
}
