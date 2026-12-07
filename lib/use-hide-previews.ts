"use client";

import { useSyncExternalStore } from "react";

const preferenceKey = "solara.hide-previews";
const preferenceChanged = "solara:preview-preference";

export function readHidePreviews(): boolean {
  try {
    return window.localStorage.getItem(preferenceKey) === "true";
  } catch {
    return true;
  }
}

export function setHidePreviews(hidden: boolean): boolean {
  try {
    window.localStorage.setItem(preferenceKey, String(hidden));
  } catch {
    return false;
  }
  window.dispatchEvent(new Event(preferenceChanged));
  return true;
}

export function subscribeHidePreviews(listener: () => void) {
  function onStorage(event: StorageEvent) {
    if (event.key === preferenceKey || event.key === null) listener();
  }
  window.addEventListener(preferenceChanged, listener);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(preferenceChanged, listener);
    window.removeEventListener("storage", onStorage);
  };
}

// The server cannot read this device preference. Omit preview text until hydration.
const hiddenOnServer = () => true;
export function useHidePreviews() {
  return useSyncExternalStore(subscribeHidePreviews, readHidePreviews, hiddenOnServer);
}

export function subscribePreviewDismiss(dismiss: () => void) {
  function onVisibilityChange() {
    if (document.hidden) dismiss();
  }
  document.addEventListener("visibilitychange", onVisibilityChange);
  window.addEventListener("pagehide", dismiss);
  return () => {
    document.removeEventListener("visibilitychange", onVisibilityChange);
    window.removeEventListener("pagehide", dismiss);
  };
}
