import { OfflineAccess } from "@/components/providers/OfflineAccess";
import { AccountTypeProvider } from "@/components/providers/AccountTypeProvider";
import { MemberThemeRuntime } from "@/components/providers/MemberThemeRuntime";
import { redirect } from "next/navigation";
import { TabBar } from "@/components/layout/TabBar";
import { TabPositionProvider } from "@/components/navigation/TabPositions";
import { LegacyHistory } from "@/components/navigation/LegacyHistory";
import { NotificationRuntime } from "@/components/notifications/NotificationRuntime";
import { NotificationToast } from "@/components/notifications/NotificationToast";
import { requireDashboardAccount } from "@/lib/auth/session";
import { getIsAdmin } from "@/lib/auth/admin";
import { isMaintenanceMode } from "@/lib/admin/settings";

export default async function DashboardLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  const { systemId, accountType } = await requireDashboardAccount();

  // While maintenance mode is on, only admins keep access to the main app;
  // everyone else is parked on the maintenance screen.
  const [maintenance, admin] = await Promise.all([isMaintenanceMode(), getIsAdmin()]);
  if (maintenance && !admin) {
    redirect("/maintenance");
  }

  return (
    <AccountTypeProvider accountType={accountType} systemId={systemId}>
      <div className="solara-dashboard min-h-[100dvh]">
        {accountType === "system" && <MemberThemeRuntime systemId={systemId} />}
        <TabPositionProvider>
          <main className="pb-[calc(env(safe-area-inset-bottom,0px)+128px)]">{children}</main>
        </TabPositionProvider>
        <TabBar />
        {accountType === "system" && <OfflineAccess systemId={systemId} />}
        <LegacyHistory />
        <NotificationRuntime />
        <NotificationToast />
      </div>
    </AccountTypeProvider>
  );
}
