import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, vi } from "vitest";
import { setShowVirtualAdapters } from "../state/network-filter";

// Solid 2 batches signal writes onto the microtask queue, while `fireEvent`
// dispatches synchronously. Without a checkpoint every DOM read right after an
// interaction sees the previous frame, which is what "flush() everywhere" in a
// Solid 2 test suite is repairing. The browser takes that checkpoint itself
// after an event, so doing it here makes jsdom behave like the runtime instead
// of making each test remember.
for (const [name, handler] of Object.entries(fireEvent)) {
  if (typeof handler !== "function") continue;
  (fireEvent as unknown as Record<string, unknown>)[name] = (...args: unknown[]) => {
    const result = (handler as (...a: unknown[]) => unknown)(...args);
    flush();
    return result;
  };
}

beforeEach(() => {
  localStorage.clear();
  setShowVirtualAdapters(false);
  document.documentElement.lang = "";
  // cleanup() only removes what it mounted. Portals and manually appended
  // nodes outlive it, and Solid 2's staged writes make that contamination show
  // up as order-dependent failures rather than as leftovers.
  for (const child of Array.from(document.body.childNodes)) child.remove();
});

afterEach(() => {
  cleanup();
  // Vitest's fake timers replace queueMicrotask too, which freezes Solid's
  // update queue; a test that leaves them on poisons every test after it.
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

// jsdom 31 implements matchMedia against a fixed 1024x768 screen, so the pane
// query matches and every test would see a desktop window. The suite is
// written for the compact shape (jsdom 30 reported every query unmatched), so
// keep a deterministic stub: no query matches unless a test overrides it.
Object.defineProperty(window, "matchMedia", {
  writable: true,
  configurable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

// jsdom has no layout, so it ships no scrollIntoView. The context menu
// scrolls the highlighted item into view as the pointer or the keyboard
// moves, which throws without this stub.
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = () => {};
}

if (!globalThis.ResizeObserver) {
  class ResizeObserverStub {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
}

if (!HTMLDialogElement.prototype.showModal) {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.open = true;
  };
}

if (!HTMLDialogElement.prototype.close) {
  HTMLDialogElement.prototype.close = function close() {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  };
}

if (!Element.prototype.scrollTo) {
  Element.prototype.scrollTo = function scrollTo() {};
}

// jsdom 31 exposes window.scrollTo only as a "not implemented" reporter. Tests
// never rely on window-level scrolling, so keep its stderr quiet.
Object.defineProperty(window, "scrollTo", {
  writable: true,
  configurable: true,
  value: () => {},
});

// jsdom has no layout engine, so every element reports a null offsetParent and
// the dialog focus trap would see no tabbable children. Report the parent
// instead so keyboard tests exercise the same list a browser would build.
Object.defineProperty(HTMLElement.prototype, "offsetParent", {
  configurable: true,
  get(this: HTMLElement) {
    return this.parentElement;
  },
});
