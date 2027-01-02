import { beforeEach, describe, expect, it, vi } from "vitest";
import { commands, type ClipboardCustomRule } from "../bindings";
import { makeClipboardRule, makeSettings } from "../test/fixtures";
import { translateCurrent } from "../i18n";
import { EngineApiError } from "./client";
import {
  clipboardRulesCopy,
  clipboardRulesExport,
  clipboardRulesImport,
  clipboardRulesList,
  clipboardRulesSave,
  setClipboardHighEntropyDetection,
} from "./clipboard";

vi.mock("../bindings", () => ({
  commands: {
    clipboardRulesList: vi.fn(),
    clipboardRulesSave: vi.fn(),
    clipboardRulesImport: vi.fn(),
    clipboardRulesExport: vi.fn(),
    clipboardRulesCopy: vi.fn(),
    setClipboardHighEntropyDetection: vi.fn(),
  },
}));

const commandsMock = commands as unknown as {
  clipboardRulesList: ReturnType<typeof vi.fn>;
  clipboardRulesCopy: ReturnType<typeof vi.fn>;
  clipboardRulesSave: ReturnType<typeof vi.fn>;
  clipboardRulesImport: ReturnType<typeof vi.fn>;
  clipboardRulesExport: ReturnType<typeof vi.fn>;
  setClipboardHighEntropyDetection: ReturnType<typeof vi.fn>;
};

beforeEach(() => {
  commandsMock.clipboardRulesList.mockReset();
  commandsMock.clipboardRulesSave.mockReset();
  commandsMock.clipboardRulesImport.mockReset();
  commandsMock.clipboardRulesExport.mockReset();
  commandsMock.clipboardRulesCopy.mockReset();
  commandsMock.setClipboardHighEntropyDetection.mockReset();
});

describe("clipboard rule commands", () => {
  it("unwraps the saved rule list", async () => {
    const rules = [makeClipboardRule()];
    commandsMock.clipboardRulesList.mockResolvedValueOnce({ status: "ok", data: rules });

    await expect(clipboardRulesList()).resolves.toEqual(rules);
    expect(commandsMock.clipboardRulesList).toHaveBeenCalledWith();
  });

  it("forwards the whole list to save and returns the normalized list", async () => {
    const rule: ClipboardCustomRule = makeClipboardRule({ id: "", name: "  Project code  " });
    const saved = [makeClipboardRule({ id: "rule-generated", name: "Project code" })];
    commandsMock.clipboardRulesSave.mockResolvedValueOnce({ status: "ok", data: saved });

    await expect(clipboardRulesSave([rule])).resolves.toEqual(saved);
    expect(commandsMock.clipboardRulesSave).toHaveBeenCalledWith([rule]);
  });

  it("forwards the imported JSON and returns the replaced list", async () => {
    const json = '{"version":1,"rules":[]}';
    const imported = [makeClipboardRule({ id: "rule-imported" })];
    commandsMock.clipboardRulesImport.mockResolvedValueOnce({ status: "ok", data: imported });

    await expect(clipboardRulesImport(json)).resolves.toEqual(imported);
    expect(commandsMock.clipboardRulesImport).toHaveBeenCalledWith(json);
  });

  it("returns the exported JSON envelope as a string", async () => {
    const exported = '{"version": 1, "rules": []}';
    commandsMock.clipboardRulesExport.mockResolvedValueOnce({ status: "ok", data: exported });

    await expect(clipboardRulesExport()).resolves.toBe(exported);
    expect(commandsMock.clipboardRulesExport).toHaveBeenCalledWith();
  });

  it("forwards the rule copy command", async () => {
    commandsMock.clipboardRulesCopy.mockResolvedValueOnce({ status: "ok", data: null });

    await expect(clipboardRulesCopy()).resolves.toBeUndefined();
    expect(commandsMock.clipboardRulesCopy).toHaveBeenCalledWith();
  });

  it("forwards the high-entropy heuristic switch and returns the settings snapshot", async () => {
    const settings = makeSettings({ clipboard_high_entropy_detection: true });
    commandsMock.setClipboardHighEntropyDetection.mockResolvedValueOnce({
      status: "ok",
      data: settings,
    });

    await expect(setClipboardHighEntropyDetection(true)).resolves.toEqual(settings);
    expect(commandsMock.setClipboardHighEntropyDetection).toHaveBeenCalledWith(true);
  });

  it("keeps the backend validation detail on originalMessage for clipboard_rule_invalid", async () => {
    const detail = "Rule 1: pattern must not be able to match empty or zero-width text";
    commandsMock.clipboardRulesSave.mockResolvedValueOnce({
      status: "error",
      error: {
        code: "clipboard_rule_invalid",
        code_number: 4308,
        message: detail,
        retryable: false,
      },
    });

    const failure = await clipboardRulesSave([]).catch((cause) => cause);
    expect(failure).toBeInstanceOf(EngineApiError);
    expect(failure.code).toBe("clipboard_rule_invalid");
    expect(failure.message).toBe(translateCurrent("error.code.clipboard_rule_invalid"));
    expect(failure.originalMessage).toBe(detail);
  });
});
