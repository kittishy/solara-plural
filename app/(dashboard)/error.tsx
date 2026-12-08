"use client";

import { useTransition } from "react";
import { useRouter } from "next/navigation";
import { ErrorState } from "@/components/ui/ErrorState";

export default function DashboardError({ reset }: { reset: () => void }) {
  const router = useRouter();
  const [retrying, startTransition] = useTransition();
  return (
    <div role="alert" className="mx-auto max-w-lg px-4 pt-14">
      <ErrorState retrying={retrying} onRetry={() => startTransition(() => {
        router.refresh();
        reset();
      })} />
    </div>
  );
}
