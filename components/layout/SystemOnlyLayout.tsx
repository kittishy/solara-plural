import type { ReactNode } from "react";
import { requireSystemAccount } from "@/lib/auth/session";

export default async function SystemOnlyLayout({ children }: { children: ReactNode }) {
  await requireSystemAccount();
  return children;
}
