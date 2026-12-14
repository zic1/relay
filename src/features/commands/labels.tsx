import {
  Ban,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  CircleSlash,
  CircleX,
  Clock,
  Eye,
  Globe,
  Hourglass,
  LoaderCircle,
  type LucideIcon,
  PencilLine,
  ShieldAlert,
  Trash2,
} from "lucide-react";
import type { Risk, RunStatus } from "@/core/exec/types";
import { cn } from "@/lib/utils";

export const RISK_META: Record<Risk, { label: string; description: string; icon: LucideIcon; tone: string }> = {
  read: {
    label: "Read-only",
    description: "Reads information without changing files.",
    icon: Eye,
    tone: "text-success bg-success/10 border-success/25",
  },
  write: {
    label: "Write",
    description: "Can create or change files in the workspace.",
    icon: PencilLine,
    tone: "text-primary bg-primary/10 border-primary/25",
  },
  network: {
    label: "Network",
    description: "Connects to the internet: downloads, uploads or remote services.",
    icon: Globe,
    tone: "text-info bg-info/10 border-info/25",
  },
  destructive: {
    label: "Destructive",
    description: "Can delete or overwrite data in a way that's hard to undo.",
    icon: Trash2,
    tone: "text-destructive bg-destructive/10 border-destructive/30",
  },
  blocked: {
    label: "Blocked",
    description: "Relay never runs this kind of command.",
    icon: ShieldAlert,
    tone: "text-destructive bg-destructive/15 border-destructive/40",
  },
};

export const STATUS_META: Record<RunStatus, { label: string; icon: LucideIcon; tone: string; spin?: boolean }> = {
  "awaiting-approval": { label: "Needs approval", icon: Hourglass, tone: "text-warning" },
  blocked: { label: "Blocked", icon: Ban, tone: "text-destructive" },
  rejected: { label: "Rejected", icon: CircleSlash, tone: "text-subtle-foreground" },
  running: { label: "Running", icon: LoaderCircle, tone: "text-primary", spin: true },
  succeeded: { label: "Succeeded", icon: CircleCheck, tone: "text-success" },
  failed: { label: "Failed", icon: CircleX, tone: "text-destructive" },
  cancelled: { label: "Cancelled", icon: CircleDashed, tone: "text-subtle-foreground" },
  "timed-out": { label: "Timed out", icon: Clock, tone: "text-warning" },
  error: { label: "Couldn't start", icon: CircleAlert, tone: "text-destructive" },
  interrupted: { label: "Interrupted", icon: CircleDashed, tone: "text-subtle-foreground" },
};

export function RiskBadge({ risk, className }: { risk: Risk; className?: string }) {
  const meta = RISK_META[risk];
  const Icon = meta.icon;
  return (
    <span
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1 rounded-sm border px-1.5 text-2xs font-medium",
        meta.tone,
        className,
      )}
      title={meta.description}
    >
      <Icon className="size-3" strokeWidth={2} />
      {meta.label}
    </span>
  );
}

export function StatusLabel({ status, exitCode, className }: { status: RunStatus; exitCode?: number | null; className?: string }) {
  const meta = STATUS_META[status];
  const Icon = meta.icon;
  return (
    <span className={cn("inline-flex items-center gap-1 text-xs", meta.tone, className)}>
      <Icon className={cn("size-3.5", meta.spin && "animate-spin")} strokeWidth={1.8} />
      {meta.label}
      {status === "failed" && exitCode != null && <span className="font-mono">({exitCode})</span>}
    </span>
  );
}

export function formatClock(iso: string | null): string {
  if (!iso) return "—";
  const d = new Date(iso);
  const sameDay = d.toDateString() === new Date().toDateString();
  return sameDay
    ? d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" })
    : d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function formatDuration(startIso: string | null, endIso: string | null, now = Date.now()): string | null {
  if (!startIso) return null;
  const ms = (endIso ? Date.parse(endIso) : now) - Date.parse(startIso);
  if (!Number.isFinite(ms) || ms < 0) return null;
  if (ms < 1000) return `${ms} ms`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(s < 10 ? 1 : 0)} s`;
  return `${Math.floor(s / 60)} min ${Math.round(s % 60)} s`;
}

export function cwdLabel(cwd: string): string {
  return cwd === "" ? "/ (workspace root)" : `/${cwd}`;
}
