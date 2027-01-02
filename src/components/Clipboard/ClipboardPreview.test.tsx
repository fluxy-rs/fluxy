import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ClipboardShareView } from "../../bindings";
import { toast } from "../../ui";
import {
  makeClipboardReportInfo,
  makeSettings,
  makeShare,
  makeSnapshot,
} from "../../test/fixtures";
import { createMockEngine } from "../../test/mock-engine";
import { renderWithEngine, settle } from "../../test/render";
import { ClipboardPreview } from "./ClipboardPreview";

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

describe("ClipboardPreview", () => {
  it("shows the masked preview and reveals the raw preview only on request", async () => {
    const [share, setShare] = createSignal(
      makeShare({
        offer_id: "offer-a",
        preview: "sk-••••••Xy9z",
        raw_preview: "sk-secret-Xy9z",
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
        content_redacted: false,
      }),
    );
    renderWithEngine(() => <ClipboardPreview share={share()} />, createMockEngine());

    expect(screen.getByText("敏感内容 · API key")).toBeInTheDocument();
    expect(screen.getByText("sk-••••••Xy9z")).toBeInTheDocument();
    expect(screen.queryByText("sk-secret-Xy9z")).not.toBeInTheDocument();

    const reveal = screen.getByRole("button", { name: "显示完整预览" });
    expect(reveal).toHaveAttribute("aria-expanded", "false");

    fireEvent.click(reveal);

    expect(screen.getByText("sk-secret-Xy9z")).toBeInTheDocument();
    expect(screen.queryByText("sk-••••••Xy9z")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "隐藏完整预览" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );

    fireEvent.click(screen.getByRole("button", { name: "隐藏完整预览" }));

    expect(screen.getByText("sk-••••••Xy9z")).toBeInTheDocument();
    expect(screen.queryByText("sk-secret-Xy9z")).not.toBeInTheDocument();

    // Changing the share identity resets the reveal to hidden.
    fireEvent.click(screen.getByRole("button", { name: "显示完整预览" }));
    expect(screen.getByText("sk-secret-Xy9z")).toBeInTheDocument();
    setShare(
      makeShare({
        offer_id: "offer-b",
        preview: "masked B",
        raw_preview: "raw B",
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
      }),
    );
    await settle();

    expect(screen.getByText("masked B")).toBeInTheDocument();
    expect(screen.queryByText("raw B")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "显示完整预览" })).toHaveAttribute(
      "aria-expanded",
      "false",
    );
  });

  it("joins kind labels and falls back to the sensitive label alone", () => {
    const engine = createMockEngine();
    renderWithEngine(
      () => (
        <div>
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-kinds",
              sensitivity: "normal",
              sensitivity_kinds: ["api_key", "jwt"],
              preview: "masked kinds",
              raw_preview: "raw kinds",
            })}
          />
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-fallback",
              sensitivity: "secret",
              sensitivity_kinds: [],
              preview: "masked fallback",
              raw_preview: "raw fallback",
            })}
          />
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-new-kinds",
              sensitivity: "normal",
              sensitivity_kinds: ["iban", "high_entropy"],
              preview: "masked new kinds",
              raw_preview: "raw new kinds",
            })}
          />
        </div>
      ),
      engine,
    );

    expect(screen.getByText("敏感内容 · API key、JWT")).toBeInTheDocument();
    expect(screen.getByText("敏感内容")).toBeInTheDocument();
    expect(screen.getByText("敏感内容 · IBAN、高熵令牌")).toBeInTheDocument();
    expect(screen.getByText("masked kinds")).toBeInTheDocument();
    expect(screen.queryByText("raw kinds")).not.toBeInTheDocument();
  });

  it("offers sensitive marking on a redacted IBAN that keeps its last four", () => {
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            preview: "[•••• 1234]",
            raw_preview: null,
            sensitivity: "secret",
            sensitivity_kinds: ["iban"],
            content_redacted: true,
          })}
        />
      ),
      createMockEngine(),
    );

    expect(screen.getByText("敏感内容 · IBAN")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "标记为敏感" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
  });

  it("explains a redacted share and never offers a reveal button", () => {
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            preview: "sk-••••••Xy9z",
            raw_preview: "sk-secret-Xy9z",
            sensitivity: "secret",
            sensitivity_kinds: ["api_key"],
            content_redacted: true,
          })}
        />
      ),
      createMockEngine(),
    );

    expect(screen.getByText("发送方已脱敏，只能查看遮蔽后的文本。")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "显示完整预览" })).not.toBeInTheDocument();
    expect(screen.queryByText("sk-secret-Xy9z")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "报告误报" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "标记为敏感" })).toBeInTheDocument();
  });

  it("drops labels, reveal and report while detection is disabled", () => {
    const engine = createMockEngine({
      snapshot: () =>
        makeSnapshot({ settings: makeSettings({ clipboard_detect_sensitive: false }) }),
    });
    renderWithEngine(
      () => (
        <div>
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-detection-off",
              preview: "masked secret",
              raw_preview: "raw secret",
              sensitivity: "secret",
              sensitivity_kinds: ["api_key"],
            })}
          />
          <ClipboardPreview
            share={makeShare({
              offer_id: "offer-redacted",
              preview: "masked redacted",
              raw_preview: "raw redacted",
              sensitivity: "secret",
              sensitivity_kinds: ["api_key"],
              content_redacted: true,
            })}
          />
        </div>
      ),
      engine,
    );

    expect(screen.getByText("raw secret")).toBeInTheDocument();
    expect(screen.queryByText("masked secret")).not.toBeInTheDocument();
    expect(screen.queryByText(/敏感内容/)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "显示完整预览" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "报告误报" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为敏感" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
    expect(screen.getByText("发送方已脱敏，只能查看遮蔽后的文本。")).toBeInTheDocument();
    expect(screen.getByText("masked redacted")).toBeInTheDocument();
    expect(screen.queryByText("raw redacted")).not.toBeInTheDocument();
  });

  it("reports a false positive with the share id and toasts path and count", async () => {
    const info = makeClipboardReportInfo({ path: "C:\\reports\\fp.jsonl", count: 3 });
    const engine = createMockEngine({
      reportClipboardFalsePositive: vi.fn(async () => info),
    });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-1");
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            offer_id: "offer-report",
            preview: "sk-••••••Xy9z",
            raw_preview: "sk-secret-Xy9z",
            sensitivity: "secret",
            sensitivity_kinds: ["api_key"],
          })}
        />
      ),
      engine,
    );

    fireEvent.click(screen.getByRole("button", { name: "报告误报" }));

    await waitFor(() =>
      expect(engine.reportClipboardFalsePositive).toHaveBeenCalledWith("offer-report"),
    );
    await waitFor(() =>
      expect(success).toHaveBeenCalledWith("已记录误报（共 3 条）：C:\\reports\\fp.jsonl"),
    );
    // Reporting must not reveal the raw preview on its own.
    expect(screen.queryByText("sk-secret-Xy9z")).not.toBeInTheDocument();
  });

  it("toasts an error when reporting fails", async () => {
    const engine = createMockEngine({
      reportClipboardFalsePositive: vi.fn(async () => {
        throw new Error("report failed");
      }),
    });
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-2");
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            sensitivity: "secret",
            sensitivity_kinds: ["otp"],
            preview: "[验证码已隐藏，6 位]",
          })}
        />
      ),
      engine,
    );

    fireEvent.click(screen.getByRole("button", { name: "报告误报" }));

    await waitFor(() => expect(error).toHaveBeenCalledWith("记录误报失败：report failed"));
  });

  it("marks a normal share as sensitive and shows the custom badge", async () => {
    const [share, setShare] = createSignal(
      makeShare({
        offer_id: "offer-mark-sensitive",
        preview: "plain preview",
        raw_preview: null,
        sensitivity: "normal",
        sensitivity_kinds: [],
      }),
    );
    const engine = createMockEngine({
      markClipboardShare: vi.fn(async (_offerId, _mark) => {
        const updated = makeShare({
          ...share(),
          preview: "••••••",
          raw_preview: "plain preview",
          sensitivity: "secret",
          sensitivity_kinds: ["custom"],
        });
        setShare(updated);
        return updated;
      }),
    });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-mark");
    renderWithEngine(() => <ClipboardPreview share={share()} />, engine);

    fireEvent.click(screen.getByRole("button", { name: "标记为敏感" }));

    await waitFor(() =>
      expect(engine.markClipboardShare).toHaveBeenCalledWith("offer-mark-sensitive", "sensitive"),
    );
    await waitFor(() => expect(success).toHaveBeenCalledWith("已标记为敏感。"));
    expect(await screen.findByText("敏感内容 · 自定义")).toBeInTheDocument();
    expect(screen.getByText("••••••")).toBeInTheDocument();
    expect(screen.queryByText("plain preview")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "标记为不敏感" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为敏感" })).not.toBeInTheDocument();
  });

  it("marks a partially masked redacted share sensitive to hide the rest", async () => {
    const [share, setShare] = createSignal(
      makeShare({
        offer_id: "offer-mark-redacted",
        preview: "sk-••••••Xy9z",
        raw_preview: null,
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
        content_redacted: true,
      }),
    );
    const engine = createMockEngine({
      markClipboardShare: vi.fn(async () => {
        const updated = makeShare({
          ...share(),
          preview: "[••••••••]",
          raw_preview: null,
          sensitivity: "secret",
          sensitivity_kinds: ["custom"],
          content_redacted: true,
        });
        setShare(updated);
        return updated;
      }),
    });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-mark-redacted");
    renderWithEngine(() => <ClipboardPreview share={share()} />, engine);

    fireEvent.click(screen.getByRole("button", { name: "标记为敏感" }));

    await waitFor(() =>
      expect(engine.markClipboardShare).toHaveBeenCalledWith("offer-mark-redacted", "sensitive"),
    );
    await waitFor(() => expect(success).toHaveBeenCalledWith("已标记为敏感。"));
    expect(await screen.findByText("[••••••••]")).toBeInTheDocument();
    expect(screen.queryByText("sk-••••••Xy9z")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为敏感" })).not.toBeInTheDocument();
    expect(screen.getByText("发送方已脱敏，只能查看遮蔽后的文本。")).toBeInTheDocument();
  });

  it("does not offer sensitive marking on a redacted share that is already fully hidden", () => {
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            offer_id: "offer-redacted-otp",
            preview: "[验证码已隐藏，6 位]",
            raw_preview: null,
            sensitivity: "ephemeral",
            sensitivity_kinds: ["otp"],
            content_redacted: true,
          })}
        />
      ),
      createMockEngine(),
    );

    expect(screen.queryByRole("button", { name: "标记为敏感" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "报告误报" })).toBeInTheDocument();
    expect(screen.getByText("[验证码已隐藏，6 位]")).toBeInTheDocument();
  });

  it("marks a sensitive share as not sensitive and shows its raw preview", async () => {
    const [share, setShare] = createSignal(
      makeShare({
        offer_id: "offer-mark-not-sensitive",
        preview: "sk-••••••Xy9z",
        raw_preview: "sk-secret-Xy9z",
        sensitivity: "secret",
        sensitivity_kinds: ["api_key"],
      }),
    );
    const engine = createMockEngine({
      markClipboardShare: vi.fn(async () => {
        const updated = makeShare({
          ...share(),
          preview: "sk-secret-Xy9z",
          raw_preview: null,
          sensitivity: "normal",
          sensitivity_kinds: [],
        });
        setShare(updated);
        return updated;
      }),
    });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-mark");
    renderWithEngine(() => <ClipboardPreview share={share()} />, engine);

    fireEvent.click(screen.getByRole("button", { name: "标记为不敏感" }));

    await waitFor(() =>
      expect(engine.markClipboardShare).toHaveBeenCalledWith(
        "offer-mark-not-sensitive",
        "not_sensitive",
      ),
    );
    await waitFor(() => expect(success).toHaveBeenCalledWith("已标记为不敏感。"));
    expect(await screen.findByText("sk-secret-Xy9z")).toBeInTheDocument();
    expect(screen.queryByText("sk-••••••Xy9z")).not.toBeInTheDocument();
    expect(screen.queryByText(/敏感内容/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "标记为敏感" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "标记为不敏感" })).not.toBeInTheDocument();
  });

  it("disables the mark control while a mark is in flight and ignores repeats", async () => {
    const pending = deferred<ClipboardShareView>();
    const mark = vi.fn(() => pending.promise);
    const engine = createMockEngine({ markClipboardShare: mark });
    const success = vi.spyOn(toast, "success").mockReturnValue("toast-marking");
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            offer_id: "offer-marking",
            preview: "plain",
            raw_preview: null,
            sensitivity: "normal",
            sensitivity_kinds: [],
          })}
        />
      ),
      engine,
    );

    const button = screen.getByRole("button", { name: "标记为敏感" });
    fireEvent.click(button);
    expect(mark).toHaveBeenCalledTimes(1);
    expect(button).toBeDisabled();
    expect(button).toHaveTextContent("标记中…");

    fireEvent.click(button);
    expect(mark).toHaveBeenCalledTimes(1);

    pending.resolve(makeShare({ offer_id: "offer-marking" }));
    await waitFor(() => expect(success).toHaveBeenCalledWith("已标记为敏感。"));
  });

  it("toasts an error when marking fails", async () => {
    const engine = createMockEngine({
      markClipboardShare: vi.fn(async () => {
        throw new Error("mark failed");
      }),
    });
    const error = vi.spyOn(toast, "error").mockReturnValue("toast-mark-error");
    renderWithEngine(
      () => (
        <ClipboardPreview
          share={makeShare({
            offer_id: "offer-mark-error",
            preview: "plain",
            raw_preview: null,
            sensitivity: "normal",
            sensitivity_kinds: [],
          })}
        />
      ),
      engine,
    );

    fireEvent.click(screen.getByRole("button", { name: "标记为敏感" }));
    await waitFor(() => expect(error).toHaveBeenCalledWith("标记失败：mark failed"));
  });

  it("leaves a normal share plain", () => {
    renderWithEngine(() => <ClipboardPreview share={makeShare()} />, createMockEngine());

    expect(screen.getByText("clipboard preview")).toBeInTheDocument();
    expect(screen.queryByText("敏感内容")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "显示完整预览" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "报告误报" })).not.toBeInTheDocument();
  });
});
