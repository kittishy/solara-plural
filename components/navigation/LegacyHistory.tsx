"use client";

import { useLayoutEffect } from "react";
import { usePathname } from "next/navigation";
import { commitLegacyPush, watchLegacyTraversal } from "./browser-history";

export function LegacyHistory() {
  const pathname = usePathname();
  useLayoutEffect(watchLegacyTraversal, []);
  useLayoutEffect(commitLegacyPush, [pathname]);
  return null;
}
