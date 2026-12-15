import { cn } from "@/lib/utils";

/** Small shared pieces for the Providers area. */

export const inputClass =
  "h-8 w-full rounded-md border border-border-strong bg-raised px-2.5 text-[13px] outline-none placeholder:text-subtle-foreground focus:border-ring disabled:opacity-50";

export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: string;
  hint?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <label className={cn("block", className)}>
      <span className="mb-1 block text-xs text-muted-foreground">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-xs text-subtle-foreground">{hint}</span>}
    </label>
  );
}

export function SectionTitle({ children, actions }: { children: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <div className="mb-2 flex min-h-6 items-center justify-between gap-3">
      <h2 className="text-xs font-medium uppercase tracking-wider text-subtle-foreground">{children}</h2>
      {actions && <div className="flex items-center gap-1.5">{actions}</div>}
    </div>
  );
}

export function ErrorText({ children }: { children: React.ReactNode }) {
  return (
    <p role="alert" className="text-xs text-destructive">
      {children}
    </p>
  );
}

/** Formats a token count as 8K / 200K / 1M. */
export function formatTokens(n: number | null): string | null {
  if (n == null) return null;
  if (n >= 1_000_000) return `${+(n / 1_000_000).toFixed(n % 1_000_000 === 0 ? 0 : 2)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}K`;
  return String(n);
}
