import { requireSystemAccount } from "@/lib/auth/session";
import Continuity from "@/components/continuity/Continuity";

export default async function ContinuityPage() {
  const systemId = await requireSystemAccount();
  return <Continuity key={systemId} systemId={systemId} />;
}
