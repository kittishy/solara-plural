"use client";

import { createContext, useState, type ReactNode } from "react";

export type TabName = "home" | "members" | "notes" | "friends" | "front" | "settings" | "notifications";
export type ListPosition = {
  accountId: string;
  list: TabName;
  filters: { search: string; category: string | null };
  scrollY: number;
};

// Scoped to this dashboard visit. Changing tabs does not rerender the provider.
export const TabPositions = createContext<Map<TabName, ListPosition> | null>(null);

export function TabPositionProvider({ children }: { children: ReactNode }) {
  const [positions] = useState(() => new Map<TabName, ListPosition>());
  return <TabPositions.Provider value={positions}>{children}</TabPositions.Provider>;
}
