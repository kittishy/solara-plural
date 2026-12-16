import { requireSystemId } from "@/lib/auth/session";
import Continuity from "@/components/continuity/Continuity";

export default async function ContinuityPage() {
  const systemId = await requireSystemId();
  return <Continuity key={systemId} systemId={systemId} />;
}
