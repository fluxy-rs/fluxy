import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { EngineApiError } from "../../api/client";
import type { ClipboardCustomRule } from "../../bindings";
import { toast } from "../../ui";
import { makeClipboardRule, makeSnapshot } from "../../test/fixtures";
import { createMockEngine, type MockEngineOptions } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardRules } from "./ClipboardRules";

afterEach(() => {
  vi.restoreAllMocks();
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

/** Backend-like normalization: empty ids get filled and names are trimmed. */
function normalizedSave() {
  return vi.fn(async (rules: ClipboardCustomRule[]) =>
    rules.map((rule, index) => ({
      ...rule,
      id: rule.id || `rule-generated-${index}`,
      name: rule.name.trim(),
    })),
  );
}

function renderRules(options: MockEngineOptions = {}) {
  const engine = createMockEngine({
    snapshot: () => makeSnapshot(),
    ...options,
  });
  renderWithEngine(() => <ClipboardRules />, engine);
  return engine;
}

function changeValue(label: string, value: string) {
  fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

function selectValue(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("ClipboardRules", () => {
  it("shows the loading state and then the empty state", async () => {
    const pending = deferred<ClipboardCustomRule[]>();
    renderRules({ clipboardRulesList: vi.fn(() => pending.promise) });
    await settle();

    expect(screen.getByText("正在读取自定义规则…")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeDisabled();

    pending.resolve([]);

    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();
    expect(screen.getByText("已保存 0 条规则")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeEnabled();
  });

  it("shows a load error and reloads on retry", async () => {
    const list = vi
      .fn()
      .mockRejectedValueOnce(new Error("disk unavailable"))
      .mockResolvedValueOnce([
        makeClipboardRule({ id: "rule-1", name: "Stored rule", pattern: "PRJ-[0-9]{6}" }),
      ]);
    renderRules({ clipboardRulesList: list });
    await settle();

    expect(await screen.findByText("读取自定义规则失败：disk unavailable")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "重试" }));
    await waitFor(() => expect(list).toHaveBeenCalledTimes(2));
    expect(await screen.findByText("Stored rule")).toBeInTheDocument();
    expect(screen.getByText("已保存 1 条规则")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeEnabled();
  });

  it("adds a rule with all fields and renders the normalized response", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const pending = deferred<ClipboardCustomRule[]>();
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesSave: vi.fn(() => pending.promise),
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "添加规则" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("名称")).toHaveValue("");
    expect(within(dialog).getByLabelText("匹配方式")).toHaveValue("regex");
    expect(within(dialog).getByLabelText("标记类型")).toHaveValue("custom");
    expect(within(dialog).getByLabelText("遮蔽方式")).toHaveValue("hidden");
    expect(within(dialog).getByLabelText("优先级")).toHaveValue(0);
    expect(within(dialog).queryByLabelText("保留开头字符数")).not.toBeInTheDocument();
    const caseSwitch = within(dialog).getByRole("switch", { name: "区分大小写" });
    expect(caseSwitch).toHaveAttribute("aria-disabled", "true");
    expect(caseSwitch).not.toBeChecked();
    expect(within(dialog).getByRole("switch", { name: "启用规则" })).toBeChecked();
    expect(within(dialog).getByText(/使用 Rust 正则语法/)).toBeInTheDocument();

    changeValue("名称", "  Intranet code  ");
    selectValue("匹配方式", "keyword");
    expect(within(dialog).getByText(/按字面文本匹配/)).toBeInTheDocument();
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).not.toHaveAttribute(
      "aria-disabled",
      "true",
    );
    // Switching keyword -> regex clears the now-irrelevant flag; switching
    // back starts clean instead of showing a stale checked state.
    fireEvent.click(within(dialog).getByRole("switch", { name: "区分大小写" }));
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).toBeChecked();
    selectValue("匹配方式", "regex");
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).not.toBeChecked();
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    selectValue("匹配方式", "keyword");
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).not.toBeChecked();
    changeValue("匹配内容", "PRJ-");
    selectValue("标记类型", "password");
    fireEvent.click(within(dialog).getByRole("switch", { name: "区分大小写" }));
    selectValue("遮蔽方式", "keep_ends");
    changeValue("保留开头字符数", "3");
    changeValue("保留结尾字符数", "5");
    changeValue("优先级", "7");
    fireEvent.click(within(dialog).getByRole("switch", { name: "启用规则" }));

    fireEvent.click(within(dialog).getByRole("button", { name: "保存" }));
    await waitFor(() => expect(engine.clipboardRulesSave).toHaveBeenCalledTimes(1));
    expect(engine.clipboardRulesSave).toHaveBeenCalledWith([
      {
        id: "",
        name: "  Intranet code  ",
        pattern: "PRJ-",
        mode: "keyword",
        case_sensitive: true,
        kind: "password",
        mask: { type: "keep_ends", head: 3, tail: 5 },
        enabled: false,
        priority: 7,
      },
    ]);
    expect(within(dialog).getByRole("button", { name: "正在保存…" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "取消" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeDisabled();

    pending.resolve([
      {
        id: "rule-generated-0",
        name: "Intranet code",
        pattern: "PRJ-",
        mode: "keyword",
        case_sensitive: true,
        kind: "password",
        mask: { type: "keep_ends", head: 3, tail: 5 },
        enabled: false,
        priority: 7,
      },
    ]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText("Intranet code")).toBeInTheDocument();
    expect(screen.getByText("密码")).toBeInTheDocument();
    expect(screen.getByText("关键词")).toBeInTheDocument();
    expect(screen.getByText("PRJ-")).toBeInTheDocument();
    expect(screen.getByText("保留首尾 3/5")).toBeInTheDocument();
    expect(screen.getByText("优先级 7")).toBeInTheDocument();
    expect(screen.getByText("已保存 1 条规则")).toBeInTheDocument();
    expect(success).toHaveBeenCalledWith("已保存规则。");
    expect(screen.getByRole("button", { name: "添加规则" })).toBeEnabled();
  });

  it("edits an existing rule in place", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const rule = makeClipboardRule({
      id: "rule-edit",
      name: "Project code",
      pattern: "PRJ-[0-9]{6}",
      kind: "custom",
      mode: "regex",
      case_sensitive: true,
      mask: { type: "hidden" },
      priority: 4,
      enabled: true,
    });
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => [rule]),
      clipboardRulesSave: normalizedSave(),
    });
    await settle();
    expect(await screen.findByText("Project code")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "编辑规则：Project code" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("名称")).toHaveValue("Project code");
    expect(within(dialog).getByLabelText("匹配内容")).toHaveValue("PRJ-[0-9]{6}");
    expect(within(dialog).getByLabelText("匹配方式")).toHaveValue("regex");
    expect(within(dialog).getByLabelText("标记类型")).toHaveValue("custom");
    expect(within(dialog).getByLabelText("遮蔽方式")).toHaveValue("hidden");
    expect(within(dialog).getByLabelText("优先级")).toHaveValue(4);
    expect(within(dialog).getByRole("switch", { name: "启用规则" })).toBeChecked();
    expect(within(dialog).getByRole("switch", { name: "区分大小写" })).not.toBeChecked();

    changeValue("名称", "Edited rule");
    selectValue("匹配方式", "keyword");
    selectValue("标记类型", "api_key");
    fireEvent.click(within(dialog).getByRole("switch", { name: "区分大小写" }));
    selectValue("遮蔽方式", "keep_ends");
    changeValue("保留开头字符数", "1");
    changeValue("保留结尾字符数", "2");
    changeValue("优先级", "-5");
    fireEvent.click(within(dialog).getByRole("button", { name: "保存" }));

    await waitFor(() => expect(engine.clipboardRulesSave).toHaveBeenCalledTimes(1));
    expect(engine.clipboardRulesSave).toHaveBeenCalledWith([
      {
        id: "rule-edit",
        name: "Edited rule",
        pattern: "PRJ-[0-9]{6}",
        mode: "keyword",
        case_sensitive: true,
        kind: "api_key",
        mask: { type: "keep_ends", head: 1, tail: 2 },
        enabled: true,
        priority: -5,
      },
    ]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText("Edited rule")).toBeInTheDocument();
    expect(screen.queryByText("Project code")).not.toBeInTheDocument();
    expect(screen.getByText("API key")).toBeInTheDocument();
    expect(screen.getByText("保留首尾 1/2")).toBeInTheDocument();
    expect(screen.getByText("优先级 -5")).toBeInTheDocument();
    expect(success).toHaveBeenCalledWith("已保存规则。");
  });

  it("renders and offers the IBAN and high-entropy kind labels", async () => {
    renderRules({
      clipboardRulesList: vi.fn(async () => [
        makeClipboardRule({ id: "rule-iban", name: "Bank account", kind: "iban" }),
        makeClipboardRule({
          id: "rule-entropy",
          name: "Random token",
          pattern: "TOKEN",
          kind: "high_entropy",
        }),
      ]),
    });
    await settle();

    expect(await screen.findByText("Bank account")).toBeInTheDocument();
    expect(screen.getByText("IBAN")).toBeInTheDocument();
    expect(screen.getByText("Random token")).toBeInTheDocument();
    expect(screen.getByText("高熵令牌")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "编辑规则：Bank account" }));
    const dialog = await screen.findByRole("dialog");
    const kindSelect = within(dialog).getByLabelText("标记类型");
    expect(within(kindSelect).getByRole("option", { name: "IBAN" })).toBeInTheDocument();
    expect(within(kindSelect).getByRole("option", { name: "高熵令牌" })).toBeInTheDocument();
    expect(kindSelect).toHaveValue("iban");
  });

  it("deletes a rule", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const first = makeClipboardRule({ id: "rule-1", name: "First rule" });
    const second = makeClipboardRule({ id: "rule-2", name: "Second rule", pattern: "SECOND" });
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => [first, second]),
      clipboardRulesSave: vi.fn(async (rules) => rules),
    });
    await settle();
    expect(await screen.findByText("First rule")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "删除规则：First rule" }));
    await waitFor(() => expect(engine.clipboardRulesSave).toHaveBeenCalledWith([second]));
    await waitFor(() => expect(screen.queryByText("First rule")).not.toBeInTheDocument());
    expect(screen.getByText("Second rule")).toBeInTheDocument();
    expect(screen.getByText("已保存 1 条规则")).toBeInTheDocument();
    expect(success).toHaveBeenCalledWith("已删除规则。");
  });

  it("toggles the enabled state of a rule", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const rule = makeClipboardRule({ id: "rule-1", name: "Project code", enabled: true });
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => [rule]),
      clipboardRulesSave: vi.fn(async (rules) => rules),
    });
    await settle();
    const toggle = await screen.findByRole("switch", { name: "启用规则：Project code" });
    expect(toggle).toBeChecked();

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(engine.clipboardRulesSave).toHaveBeenCalledWith([{ ...rule, enabled: false }]),
    );
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "启用规则：Project code" })).not.toBeChecked(),
    );
    expect(success).toHaveBeenCalledWith("已更新规则状态。");
  });

  it("keeps the list consistent and toasts when a toggle or delete fails", async () => {
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-2");
    const first = makeClipboardRule({ id: "rule-1", name: "First rule" });
    const second = makeClipboardRule({ id: "rule-2", name: "Second rule", pattern: "SECOND" });
    renderRules({
      clipboardRulesList: vi.fn(async () => [first, second]),
      clipboardRulesSave: vi.fn(async () => {
        throw new Error("disk full");
      }),
    });
    await settle();
    expect(await screen.findByText("First rule")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("switch", { name: "启用规则：First rule" }));
    await waitFor(() => expect(error).toHaveBeenCalledWith("更新规则状态失败：disk full"));
    expect(screen.getByRole("switch", { name: "启用规则：First rule" })).toBeChecked();

    fireEvent.click(screen.getByRole("button", { name: "删除规则：First rule" }));
    await waitFor(() => expect(error).toHaveBeenCalledWith("删除规则失败：disk full"));
    expect(screen.getByText("First rule")).toBeInTheDocument();
    expect(screen.getByText("已保存 2 条规则")).toBeInTheDocument();
  });

  it("keeps the editor open with the backend validation detail on failure", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesSave: vi.fn(async () => {
        throw new Error("rule 0: pattern must not be empty");
      }),
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "添加规则" }));
    const dialog = await screen.findByRole("dialog");
    changeValue("名称", "Broken rule");
    fireEvent.click(within(dialog).getByRole("button", { name: "保存" }));

    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("保存规则失败：rule 0: pattern must not be empty");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("名称")).toHaveValue("Broken rule");
    expect(engine.clipboardRulesSave).toHaveBeenCalledTimes(1);
    expect(success).not.toHaveBeenCalled();
    expect(screen.getByText(/还没有自定义规则/)).toBeInTheDocument();
  });

  it("imports rules from JSON and replaces the list", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const imported = [
      makeClipboardRule({
        id: "rule-imported",
        name: "Imported rule",
        pattern: "SECRET",
        kind: "api_key",
      }),
    ];
    const importRules = vi.fn(async () => imported);
    renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesImport: importRules,
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "导入" }));
    const dialog = await screen.findByRole("dialog");
    const json = '{"version": 1, "rules": []}';
    fireEvent.input(within(dialog).getByLabelText("导入规则"), { target: { value: json } });
    fireEvent.click(within(dialog).getByRole("button", { name: "导入并替换" }));

    await waitFor(() => expect(importRules).toHaveBeenCalledWith(json));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(await screen.findByText("Imported rule")).toBeInTheDocument();
    expect(screen.getByText("API key")).toBeInTheDocument();
    expect(screen.getByText("已保存 1 条规则")).toBeInTheDocument();
    expect(success).toHaveBeenCalledWith("已导入 1 条规则。");
  });

  it("shows an import error inline and keeps the pasted JSON", async () => {
    const importRules = vi.fn(async () => {
      throw new Error("rule 0: invalid regex: unclosed group");
    });
    renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesImport: importRules,
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "导入" }));
    const dialog = await screen.findByRole("dialog");
    const json = '{"version":1,"rules":[{"name":"bad"}]}';
    fireEvent.input(within(dialog).getByLabelText("导入规则"), { target: { value: json } });
    fireEvent.click(within(dialog).getByRole("button", { name: "导入并替换" }));

    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("导入规则失败：rule 0: invalid regex: unclosed group");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("导入规则")).toHaveValue(json);
    expect(screen.getByText(/还没有自定义规则/)).toBeInTheDocument();
  });

  it("shows the localized validation summary with the backend detail", async () => {
    renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesImport: vi.fn(async () => {
        throw new EngineApiError({
          code: "clipboard_rule_invalid",
          code_number: 4308,
          message: "Rule 1: mask head 9 exceeds maximum 8",
          retryable: false,
        });
      }),
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "导入" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.input(within(dialog).getByLabelText("导入规则"), { target: { value: "[]" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "导入并替换" }));

    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(
      "导入规则失败：自定义规则无效: Rule 1: mask head 9 exceeds maximum 8",
    );
  });

  it("opens the export dialog with the exported JSON", async () => {
    const exported = '{\n  "version": 1,\n  "rules": []\n}';
    const exportRules = vi.fn(async () => exported);
    renderRules({
      clipboardRulesList: vi.fn(async () => [makeClipboardRule()]),
      clipboardRulesExport: exportRules,
    });
    await settle();
    expect(await screen.findByText("Project code")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "导出" }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(exportRules).toHaveBeenCalledTimes(1));
    const textarea = await within(dialog).findByLabelText("导出规则");
    await waitFor(() => expect(textarea).toHaveValue(exported));
    expect(textarea).toHaveAttribute("readonly");
    expect(within(dialog).getByRole("button", { name: "复制" })).toBeEnabled();
  });

  it("copies the exported JSON through the backend clipboard command", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesExport: vi.fn(async () => '{"version":1,"rules":[]}'),
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "导出" }));
    const dialog = await screen.findByRole("dialog");
    const copy = within(dialog).getByRole("button", { name: "复制" });
    await waitFor(() => expect(copy).toBeEnabled());
    fireEvent.click(copy);
    await waitFor(() => expect(engine.clipboardRulesCopy).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已复制规则 JSON。"));
  });

  it("reports a failed export copy", async () => {
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-1");
    renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesExport: vi.fn(async () => '{"version":1,"rules":[]}'),
      clipboardRulesCopy: vi.fn(async () => {
        throw new Error("clipboard busy");
      }),
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "导出" }));
    const dialog = await screen.findByRole("dialog");
    const copy = within(dialog).getByRole("button", { name: "复制" });
    await waitFor(() => expect(copy).toBeEnabled());
    fireEvent.click(copy);
    await waitFor(() => expect(error).toHaveBeenCalledWith("无法复制规则 JSON：clipboard busy"));
  });

  it("shows an export failure in the dialog and retries", async () => {
    const exportRules = vi
      .fn()
      .mockRejectedValueOnce(new Error("disk full"))
      .mockResolvedValueOnce('{"version":1,"rules":[]}');
    renderRules({
      clipboardRulesList: vi.fn(async () => []),
      clipboardRulesExport: exportRules,
    });
    await settle();
    expect(await screen.findByText(/还没有自定义规则/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "导出" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("导出规则失败：disk full")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "重试" }));
    await waitFor(() => expect(exportRules).toHaveBeenCalledTimes(2));
    const textarea = await within(dialog).findByLabelText("导出规则");
    await waitFor(() => expect(textarea).toHaveValue('{"version":1,"rules":[]}'));
  });

  it("disables list controls while a toggle save is in flight", async () => {
    const pending = deferred<ClipboardCustomRule[]>();
    const rule = makeClipboardRule({ id: "rule-1", name: "Project code", enabled: true });
    const engine = renderRules({
      clipboardRulesList: vi.fn(async () => [rule]),
      clipboardRulesSave: vi.fn(() => pending.promise),
    });
    await settle();
    const toggle = await screen.findByRole("switch", { name: "启用规则：Project code" });
    fireEvent.click(toggle);
    await waitFor(() => expect(engine.clipboardRulesSave).toHaveBeenCalledTimes(1));

    expect(toggle).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByRole("button", { name: "编辑规则：Project code" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "删除规则：Project code" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "导入" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "导出" })).toBeDisabled();

    pending.resolve([{ ...rule, enabled: false }]);
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "启用规则：Project code" })).not.toBeChecked(),
    );
    expect(screen.getByRole("switch", { name: "启用规则：Project code" })).not.toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getByRole("button", { name: "添加规则" })).toBeEnabled();
  });
});
