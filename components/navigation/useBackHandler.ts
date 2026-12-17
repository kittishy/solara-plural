"use client";

import { useEffect, useRef } from "react";
import { pushBackHandler } from "./back-stack";

/**
 * Intercepts the mobile/browser Back button while `active` is true,
 * calling `onBack` instead of leaving the current screen or closing the app.
 */
export function useBackHandler(active: boolean, onBack: () => void) {
  const onBackRef = useRef(onBack);
  onBackRef.current = onBack;

  useEffect(() => {
    if (!active) return;
    return pushBackHandler(() => onBackRef.current());
  }, [active]);
}
