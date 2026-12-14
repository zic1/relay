import type { LucideIcon } from "lucide-react";

/**
 * Honest state for areas whose backend does not exist yet.
 * Deliberately has no buttons: nothing here should look operational.
 */
export function NotYetAvailable({
  icon: Icon,
  title,
  description,
  milestone,
  planned,
}: {
  icon: LucideIcon;
  title: string;
  description: string;
  milestone: string;
  planned: string[];
}) {
  return (
    <div className="flex h-full items-start justify-center px-8 pt-[14vh]">
      <div className="w-full max-w-md">
        <Icon className="mb-5 size-6 text-subtle-foreground" strokeWidth={1.4} aria-hidden />
        <div className="mb-1.5 flex items-center gap-2">
          <h2 className="text-base font-medium tracking-tight">{title}</h2>
          <span className="rounded-sm border border-primary/25 px-1.5 py-px font-mono text-2xs text-primary/90">
            {milestone}
          </span>
        </div>
        <p className="mb-6 leading-relaxed text-muted-foreground">{description}</p>
        <ul className="space-y-2 border-l pl-4 text-muted-foreground">
          {planned.map((item) => (
            <li key={item} className="text-xs leading-relaxed">
              {item}
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
