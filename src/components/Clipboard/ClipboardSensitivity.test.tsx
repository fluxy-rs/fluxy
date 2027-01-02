import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ClipboardReportInfo, SettingsSnapshot } from "../../bindings";
import { toast } from "../../ui";
import {
  makeClipboardRule,
  makeClipboardReportInfo,
  makeSettings,
  makeShare,
  makeSnapshot,
} from "../../test/fixtures";
import { createMockEngine, type MockEngineOptions } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardPreview } from "./ClipboardPreview";
import { ClipboardSensitivity } from "./ClipboardSensitivity";

afterEach(() => {
  vi.restoreAllMocks();
});

function renderSensitivity(options: MockEngineOptions = {}) {
  const engine = createMockEngine({
    snapshot: () => makeSnapshot(),
    clipboardReportsInfo: vi.fn(async () => makeClipboardReportInfo()),
    ...options,
  });
  renderWithEngine(() => <ClipboardSensitivity />, engine);
  return engine;
}

describe("ClipboardSensitivity", () => {
  it("saves the detection and redaction switches through the engine", async () => {
    const [snapshot, setSnapshot] = createSignal(makeSnapshot());
    const engine = createMockEngine({
      snapshot,
      setClipboardDetectSensitive: vi.fn(async (enabled: boolean) => {
        const settings = makeSettings({
          ...snapshot().settings,
          clipboard_detect_sensitive: enabled,
        });
        setSnapshot({ ...snapshot(), settings });
        return settings;
      }),
      setClipboardRedactSensitive: vi.fn(async (enabled: boolean) => {
        const settings = makeSettings({
          ...snapshot().settings,
          clipboard_redact_sensitive: enabled,
        });
        setSnapshot({ ...snapshot(), settings });
        return settings;
      }),
      clipboardReportsInfo: vi.fn(async () => makeClipboardReportInfo()),
    });
    renderWithEngine(() => <ClipboardSensitivity />, engine);
    await settle();

    const detect = screen.getByRole("switch", { name: "敏感内容识别与预览遮蔽" });
    const redact = screen.getByRole("switch", { name: "发送时脱敏敏感内容" });
    const entropy = screen.getByRole("switch", { name: "检测高熵令牌" });
    expect(detect).toBeChecked();
    expect(redact).not.toBeChecked();
    expect(redact).not.toHaveAttribute("aria-disabled", "true");
    expect(entropy).not.toBeChecked();
    expect(entropy).not.toHaveAttribute("aria-disabled", "true");
    expect(screen.queryByText(/此项暂不生效/)).not.toBeInTheDocument();

    fireEvent.click(detect);
    await waitFor(() => expect(engine.setClipboardDetectSensitive).toHaveBeenCalledWith(false));
    await waitFor(() => expect(detect).not.toBeChecked());
    await waitFor(() => expect(redact).toHaveAttribute("aria-disabled", "true"));
    await waitFor(() => expect(entropy).toHaveAttribute("aria-disabled", "true"));
    await waitFor(() =>
      expect(detect).not.toHaveAttribute("aria-disabled", "true"),
    );

    fireEvent.click(detect);
    await waitFor(() => expect(engine.setClipboardDetectSensitive).toHaveBeenCalledWith(true));
    await waitFor(() =>
      expect(redact).not.toHaveAttribute("aria-disabled", "true"),
    );
    await waitFor(() =>
      expect(entropy).not.toHaveAttribute("aria-disabled", "true"),
    );
    await waitFor(() =>
      expect(detect).not.toHaveAttribute("aria-disabled", "true"),
    );

    fireEvent.click(redact);
    await waitFor(() => expect(engine.setClipboardRedactSensitive).toHaveBeenCalledWith(true));
    await waitFor(() => expect(redact).toBeChecked());
  });

  it("disables send-time redaction while detection is off", async () => {
    renderSensitivity({
      snapshot: () =>
        makeSnapshot({
          settings: makeSettings({
            clipboard_detect_sensitive: false,
            clipboard_redact_sensitive: true,
            clipboard_high_entropy_detection: true,
          }),
        }),
    });
    await settle();

    expect(screen.getByRole("switch", { name: "发送时脱敏敏感内容" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getByRole("switch", { name: "检测高熵令牌" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getAllByText(/此项暂不生效/)).toHaveLength(2);
  });

  it("saves the high-entropy switch with the opposite of its current value", async () => {
    const [snapshot, setSnapshot] = createSignal(makeSnapshot());
    const engine = createMockEngine({
      snapshot,
      setClipboardHighEntropyDetection: vi.fn(async (enabled: boolean) => {
        const settings = makeSettings({
          ...snapshot().settings,
          clipboard_high_entropy_detection: enabled,
        });
        setSnapshot({ ...snapshot(), settings });
        return settings;
      }),
      clipboardReportsInfo: vi.fn(async () => makeClipboardReportInfo()),
    });
    renderWithEngine(() => <ClipboardSensitivity />, engine);
    await settle();

    const entropy = screen.getByRole("switch", { name: "检测高熵令牌" });
    expect(entropy).not.toBeChecked();

    fireEvent.click(entropy);
    await waitFor(() => expect(engine.setClipboardHighEntropyDetection).toHaveBeenCalledWith(true));
    await waitFor(() => expect(entropy).toBeChecked());

    fireEvent.click(entropy);
    await waitFor(() =>
      expect(engine.setClipboardHighEntropyDetection).toHaveBeenCalledWith(false),
    );
    await waitFor(() => expect(entropy).not.toBeChecked());
  });

  it("disables the high-entropy switch while detection is off and ignores clicks", async () => {
    const engine = renderSensitivity({
      snapshot: () =>
        makeSnapshot({
          settings: makeSettings({
            clipboard_detect_sensitive: false,
            clipboard_high_entropy_detection: true,
          }),
        }),
    });
    await settle();

    const entropy = screen.getByRole("switch", { name: "检测高熵令牌" });
    expect(entropy).toBeChecked();
    expect(entropy).toHaveAttribute("aria-disabled", "true");

    fireEvent.click(entropy);
    expect(engine.setClipboardHighEntropyDetection).not.toHaveBeenCalled();
  });

  it("toasts an error when saving the high-entropy setting fails", async () => {
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-3");
    renderSensitivity({
      setClipboardHighEntropyDetection: vi.fn(async () => {
        throw new Error("disk full");
      }),
    });
    await settle();

    fireEvent.click(screen.getByRole("switch", { name: "检测高熵令牌" }));

    await waitFor(() => expect(error).toHaveBeenCalledWith("保存设置失败：disk full"));
  });

  it("disables the other switches while a high-entropy save is in flight", async () => {
    let resolveSave!: (settings: SettingsSnapshot) => void;
    const pending = new Promise<SettingsSnapshot>((resolve) => {
      resolveSave = resolve;
    });
    const engine = renderSensitivity({
      setClipboardHighEntropyDetection: vi.fn(() => pending),
    });
    await settle();

    const detect = screen.getByRole("switch", { name: "敏感内容识别与预览遮蔽" });
    const redact = screen.getByRole("switch", { name: "发送时脱敏敏感内容" });
    const entropy = screen.getByRole("switch", { name: "检测高熵令牌" });
    fireEvent.click(entropy);
    await waitFor(() => expect(engine.setClipboardHighEntropyDetection).toHaveBeenCalledWith(true));

    expect(detect).toHaveAttribute("aria-disabled", "true");
    expect(redact).toHaveAttribute("aria-disabled", "true");
    expect(entropy).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(redact);
    expect(engine.setClipboardRedactSensitive).not.toHaveBeenCalled();

    resolveSave(makeSettings({ clipboard_high_entropy_detection: true }));
    await waitFor(() =>
      expect(detect).not.toHaveAttribute("aria-disabled", "true"),
    );
    expect(redact).not.toHaveAttribute("aria-disabled", "true");
    expect(entropy).not.toHaveAttribute("aria-disabled", "true");
  });

  it("keeps custom rule management usable while detection is off", async () => {
    renderSensitivity({
      snapshot: () =>
        makeSnapshot({
          settings: makeSettings({
            clipboard_detect_sensitive: false,
            clipboard_redact_sensitive: true,
          }),
        }),
      clipboardRulesList: vi.fn(async () => [
        makeClipboardRule({ id: "rule-stored", name: "Stored rule" }),
      ]),
    });
    await settle();

    expect(await screen.findByText("Stored rule")).toBeInTheDocument();
    expect(screen.getByText(/自定义规则只在敏感内容识别开启时生效/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "添加规则" })).toBeEnabled();
    expect(screen.getByRole("switch", { name: "启用规则：Stored rule" })).not.toHaveAttribute(
      "aria-disabled",
      "true",
    );
  });

  it("toasts an error when saving a setting fails", async () => {
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-2");
    renderSensitivity({
      setClipboardDetectSensitive: vi.fn(async () => {
        throw new Error("disk full");
      }),
    });
    await settle();

    fireEvent.click(screen.getByRole("switch", { name: "敏感内容识别与预览遮蔽" }));

    await waitFor(() => expect(error).toHaveBeenCalledWith("保存设置失败：disk full"));
  });

  it("shows the report path and count after loading", async () => {
    let resolveInfo!: (info: ClipboardReportInfo) => void;
    const pending = new Promise<ClipboardReportInfo>((resolve) => {
      resolveInfo = resolve;
    });
    renderSensitivity({ clipboardReportsInfo: vi.fn(() => pending) });
    await settle();

    expect(screen.getByText("正在读取误报记录…")).toBeInTheDocument();
    resolveInfo(makeClipboardReportInfo({ path: "C:\\data\\fp.jsonl", count: 4 }));

    expect(await screen.findByText("C:\\data\\fp.jsonl")).toBeInTheDocument();
    expect(screen.getByText("已记录 4 条")).toBeInTheDocument();
  });

  it("shows a load error with a retry that reloads the reports", async () => {
    const engine = renderSensitivity({
      clipboardReportsInfo: vi
        .fn()
        .mockRejectedValueOnce(new Error("disk unavailable"))
        .mockResolvedValueOnce(makeClipboardReportInfo({ path: "C:\\data\\fp.jsonl", count: 2 })),
    });
    await settle();

    expect(await screen.findByText("读取误报记录失败：disk unavailable")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "重试" }));

    await waitFor(() => expect(engine.clipboardReportsInfo).toHaveBeenCalledTimes(2));
    expect(await screen.findByText("C:\\data\\fp.jsonl")).toBeInTheDocument();
    expect(screen.getByText("已记录 2 条")).toBeInTheDocument();
  });

  it("opens the report file on desktop and clears it after confirmation", async () => {
    const info = makeClipboardReportInfo({ path: "C:\\data\\fp.jsonl", count: 2 });
    const engine = renderSensitivity({
      clipboardReportsInfo: vi.fn(async () => info),
      clearClipboardReports: vi.fn(async () =>
        makeClipboardReportInfo({ path: info.path, count: 0 }),
      ),
    });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    await settle();
    expect(await screen.findByText("C:\\data\\fp.jsonl")).toBeInTheDocument();
    expect(screen.getByText("已记录 2 条")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "打开记录文件" }));
    await waitFor(() => expect(engine.openClipboardReports).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole("button", { name: "清空记录" }));
    expect(screen.getByText("清空误报记录？")).toBeInTheDocument();
    expect(engine.clearClipboardReports).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "确认清空" }));
    await waitFor(() => expect(engine.clearClipboardReports).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("已记录 0 条")).toBeInTheDocument();
    expect(success).toHaveBeenCalledWith("已清空误报记录。");
  });

  it("refreshes the report count after reporting from a preview", async () => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    const engine = createMockEngine({ snapshot: () => makeSnapshot() });
    renderWithEngine(
      () => (
        <>
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-report-count",
              preview: "sk-••••••Xy9z",
              raw_preview: "sk-secret-Xy9z",
              sensitivity: "secret",
              sensitivity_kinds: ["api_key"],
            })}
          />
          <ClipboardSensitivity />
        </>
      ),
      engine,
    );
    await settle();
    expect(await screen.findByText("已记录 0 条")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "报告误报" }));

    expect(await screen.findByText("已记录 1 条")).toBeInTheDocument();
    expect(success).toHaveBeenCalled();
  });

  it("hides the open-file action on Android even though the Tauri bridge exists", async () => {
    renderSensitivity({
      desktop: true,
      mobile: () => true,
      clipboardReportsInfo: vi.fn(async () =>
        makeClipboardReportInfo({ path: "C:\\data\\fp.jsonl", count: 1 }),
      ),
    });
    await settle();

    expect(await screen.findByText("C:\\data\\fp.jsonl")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "打开记录文件" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "清空记录" })).toBeInTheDocument();
  });
});
