import { afterEach, expect, it, vi } from "vitest";
import {
  readHidePreviews, setHidePreviews, subscribeHidePreviews, subscribePreviewDismiss,
} from "../use-hide-previews";

afterEach(() => vi.unstubAllGlobals());

function setupBrowser() {
  const values = new Map<string, string>();
  const win = Object.assign(new EventTarget(), {
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
    },
  });
  const doc = Object.assign(new EventTarget(), { hidden: false });
  vi.stubGlobal("window", win);
  vi.stubGlobal("document", doc);
  return { win, doc };
}

it("conceals previews when storage can't be read", () => {
  vi.stubGlobal("window", { get localStorage() { throw new Error("blocked"); } });
  expect(readHidePreviews()).toBe(true);
  expect(setHidePreviews(false)).toBe(false);
});

it("defaults to showing previews and synchronizes local changes", () => {
  setupBrowser();
  const changed = vi.fn();
  const unsubscribe = subscribeHidePreviews(changed);
  expect(readHidePreviews()).toBe(false);
  expect(setHidePreviews(true)).toBe(true);
  expect(readHidePreviews()).toBe(true);
  expect(changed).toHaveBeenCalledOnce();
  unsubscribe();
  setHidePreviews(false);
  expect(changed).toHaveBeenCalledOnce();
});

it("dismisses revealed content when backgrounded or entering the back-forward cache", () => {
  const { doc, win } = setupBrowser();
  const dismiss = vi.fn();
  const unsubscribe = subscribePreviewDismiss(dismiss);
  doc.dispatchEvent(new Event("visibilitychange"));
  expect(dismiss).not.toHaveBeenCalled();
  doc.hidden = true;
  doc.dispatchEvent(new Event("visibilitychange"));
  win.dispatchEvent(new Event("pagehide"));
  expect(dismiss).toHaveBeenCalledTimes(2);
  unsubscribe();
  win.dispatchEvent(new Event("pagehide"));
  expect(dismiss).toHaveBeenCalledTimes(2);
});
