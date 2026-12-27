import { describe, expect, it } from "vitest";
import { isActivePath } from "./nav";

describe("isActivePath", () => {
  it("marks devices as current on the root and legacy device routes", () => {
    expect(isActivePath("/", "/devices")).toBe(true);
    expect(isActivePath("/transfers", "/devices")).toBe(true);
    expect(isActivePath("/chat/peer-1", "/devices")).toBe(true);
    expect(isActivePath("/", "/settings")).toBe(false);
  });
});
