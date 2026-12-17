export const BACK_GUARD_KEY = "solaraBackGuard";

type BackEntry = {
  id: string;
  onBack: () => void;
  consumed: boolean;
  skipHistoryBack: boolean;
};

let nextId = 1;
const stack: BackEntry[] = [];
let listening = false;
let ignoreNextPopState = false;
let ignoreTimer: ReturnType<typeof setTimeout> | null = null;

function detachIfEmpty() {
  if (stack.length === 0 && listening && typeof window !== "undefined") {
    window.removeEventListener("popstate", handlePopState);
    listening = false;
  }
}

function handlePopState() {
  if (ignoreNextPopState) {
    ignoreNextPopState = false;
    if (ignoreTimer !== null) {
      clearTimeout(ignoreTimer);
      ignoreTimer = null;
    }
    return;
  }

  const top = stack.pop();
  if (!top) {
    detachIfEmpty();
    return;
  }

  top.consumed = true;
  detachIfEmpty();
  top.onBack();
}

/**
 * Registers a LIFO back-button handler backed by a synthetic history entry.
 * Pressing the device/browser Back button pops the top handler and invokes `onBack`
 * instead of navigating away or closing the app.
 */
export function pushBackHandler(onBack: () => void): () => void {
  if (typeof window === "undefined" || typeof window.history?.pushState !== "function") {
    return () => {};
  }

  const entry: BackEntry = {
    id: `solara-back-${nextId++}`,
    onBack,
    consumed: false,
    skipHistoryBack: false,
  };

  if (!listening) {
    window.addEventListener("popstate", handlePopState);
    listening = true;
  }

  stack.push(entry);

  try {
    const currentState =
      window.history.state && typeof window.history.state === "object"
        ? (window.history.state as Record<string, unknown>)
        : {};
    window.history.pushState({ ...currentState, [BACK_GUARD_KEY]: entry.id }, "");
  } catch {
    // Ignore restricted history environments.
  }

  return () => {
    const index = stack.indexOf(entry);
    if (index !== -1) {
      stack.splice(index, 1);
    }
    detachIfEmpty();

    if (
      !entry.consumed &&
      !entry.skipHistoryBack &&
      typeof window.history?.back === "function" &&
      (window.history.state as Record<string, unknown> | null)?.[BACK_GUARD_KEY] === entry.id
    ) {
      ignoreNextPopState = true;
      if (ignoreTimer !== null) clearTimeout(ignoreTimer);
      ignoreTimer = setTimeout(() => {
        ignoreNextPopState = false;
        ignoreTimer = null;
      }, 100);
      window.history.back();
    }
  };
}

/**
 * Marks active back-guard entries so closing an overlay during an in-app
 * route transition does not call `history.back()` and undo the navigation.
 */
export function skipBackCleanupForNavigation() {
  for (const entry of stack) {
    entry.skipHistoryBack = true;
  }
}

export function resetBackStackForTests() {
  stack.length = 0;
  ignoreNextPopState = false;
  if (ignoreTimer !== null) {
    clearTimeout(ignoreTimer);
    ignoreTimer = null;
  }
  if (listening && typeof window !== "undefined") {
    window.removeEventListener("popstate", handlePopState);
  }
  listening = false;
}
