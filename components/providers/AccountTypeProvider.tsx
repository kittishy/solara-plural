"use client";

import { createContext, useContext, type ReactNode } from "react";
import type { AccountType } from "@/lib/friends";

// Supplied by the authenticated server layout. A JWT may predate a type switch.
type Account = { accountType: AccountType; systemId: string };
const AccountContext = createContext<Account | null>(null);

export function AccountTypeProvider({ children, ...account }: Account & { children: ReactNode }) {
  return <AccountContext.Provider value={account}>{children}</AccountContext.Provider>;
}

export function useAccountType(): AccountType {
  return useContext(AccountContext)?.accountType ?? "system";
}

export function useDashboardSystemId() {
  return useContext(AccountContext)?.systemId;
}
