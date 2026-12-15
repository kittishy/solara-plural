export default function AuthLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <div className="solara-canvas min-h-[100dvh] flex items-center justify-center bg-[var(--ios-bg)] px-4 pt-[max(1.5rem,var(--safe-top))] pb-[max(1.5rem,var(--safe-bottom))]">
      <div className="w-full max-w-sm">{children}</div>
    </div>
  );
}
