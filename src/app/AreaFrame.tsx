import type { AreaDefinition } from "./areas";

/** Common chrome for every area: a slim header and a content region. */
export function AreaFrame({
  area,
  meta,
  children,
}: {
  area: AreaDefinition;
  meta?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section aria-label={area.label} className="flex h-full min-w-0 flex-1 flex-col">
      <header className="flex h-10 shrink-0 items-center gap-3 border-b px-4">
        <h1 className="text-[13px] font-medium tracking-tight">{area.label}</h1>
        {meta && <div className="text-xs text-subtle-foreground">{meta}</div>}
      </header>
      <div className="min-h-0 flex-1 overflow-auto">{children}</div>
    </section>
  );
}
