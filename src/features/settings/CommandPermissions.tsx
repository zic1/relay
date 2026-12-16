import { useState } from "react";
import type { ExecPolicy } from "@/core/exec/types";
import { errorMessage } from "@/core/ipc/errors";
import { useCommands } from "@/features/commands/CommandsProvider";
import { RiskBadge } from "@/features/commands/labels";
import { cn } from "@/lib/utils";
import { CommandRules } from "./CommandRules";

const TIMEOUTS = [30, 60, 120, 300, 600, 1800, 3600];

function formatTimeout(secs: number) {
  return secs < 60 ? `${secs} seconds` : `${secs / 60} minute${secs === 60 ? "" : "s"}`;
}

/** The user's command policy. Stored and enforced in Rust; only read-only commands are configurable. */
export function CommandPermissions() {
  const { policy, setPolicy, available } = useCommands();
  const [error, setError] = useState<string | null>(null);

  const update = async (patch: Partial<ExecPolicy>) => {
    if (!policy) return;
    setError(null);
    try {
      await setPolicy({ ...policy, ...patch });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  if (!available) {
    return <p className="border-y py-3 text-xs text-subtle-foreground">Available in the desktop app.</p>;
  }
  if (!policy) {
    return <p className="border-y py-3 text-xs text-subtle-foreground">Loading…</p>;
  }

  return (
    <div className="divide-y border-y">
      <fieldset className="py-3">
        <legend className="float-left mb-2 flex w-full items-center gap-2">
          <RiskBadge risk="read" /> commands
        </legend>
        <div className="clear-both grid grid-cols-2 gap-2">
          <Choice
            checked={policy.readOnly === "ask"}
            onSelect={() => void update({ readOnly: "ask" })}
            title="Ask every time"
            description="Every read-only command an agent asks for waits for your approval."
          />
          <Choice
            checked={policy.readOnly === "auto"}
            onSelect={() => void update({ readOnly: "auto" })}
            title="Run automatically"
            description="Agent commands like git status or ls run right away. They're still recorded in the agent log."
          />
        </div>
      </fieldset>

      <div className="flex items-start justify-between gap-6 py-3">
        <div>
          <div className="flex flex-wrap items-center gap-1.5">
            <RiskBadge risk="write" />
            <RiskBadge risk="network" />
            <RiskBadge risk="destructive" />
          </div>
          <p className="mt-1.5 text-xs text-subtle-foreground">
            Always need your approval when an agent asks. Destructive ones are confirmed again in a system dialog.
          </p>
        </div>
        <span className="shrink-0 text-xs text-muted-foreground">Always ask</span>
      </div>

      <div className="flex items-start justify-between gap-6 py-3">
        <div>
          <RiskBadge risk="blocked" />
          <p className="mt-1.5 text-xs text-subtle-foreground">
            Shells, privilege escalation, system tools and anything that reaches outside the workspace. Never run, whoever asks.
          </p>
        </div>
        <span className="shrink-0 text-xs text-muted-foreground">Never run</span>
      </div>

      <CommandRules policy={policy} onSave={(rules) => setPolicy({ ...policy, rules })} />

      <label className="flex items-center justify-between gap-6 py-3">
        <span>
          <span className="block">Default timeout</span>
          <span className="text-xs text-subtle-foreground">The command and everything it started are stopped after this.</span>
        </span>
        <select
          value={policy.defaultTimeoutSecs}
          onChange={(e) => void update({ defaultTimeoutSecs: Number(e.target.value) })}
          className="h-7 rounded-sm border border-border-strong bg-raised px-2 text-xs"
        >
          {[...new Set([...TIMEOUTS, policy.defaultTimeoutSecs])].sort((a, b) => a - b).map((s) => (
            <option key={s} value={s}>
              {formatTimeout(s)}
            </option>
          ))}
        </select>
      </label>
      {error && <p role="alert" className="py-2 text-xs text-destructive">{error}</p>}
    </div>
  );
}

function Choice({ checked, onSelect, title, description }: { checked: boolean; onSelect: () => void; title: string; description: string }) {
  return (
    <label
      className={cn(
        "flex cursor-pointer gap-2.5 rounded-md border p-2.5 hover:bg-white/[0.02]",
        checked && "border-primary/50 bg-primary/[0.06]",
      )}
    >
      <input type="radio" name="read-only-mode" checked={checked} onChange={onSelect} className="mt-0.5 accent-[var(--primary)]" />
      <span>
        <span className="block text-[13px]">{title}</span>
        <span className="text-xs text-subtle-foreground">{description}</span>
      </span>
    </label>
  );
}
