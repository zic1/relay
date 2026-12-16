import { Ban, Hand, Trash2 } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { CommandRule, ExecPolicy, RuleAction } from "@/core/exec/types";
import { errorMessage } from "@/core/ipc/errors";
import { cn } from "@/lib/utils";
import { Segmented } from "./controls";

const ACTIONS: readonly { value: RuleAction; label: string }[] = [
  { value: "ask", label: "Always ask" },
  { value: "block", label: "Block" },
];

/**
 * Agent command rules. Rust validates and stores them and applies them to every agent
 * command; they can only add approval or block, never skip approval.
 */
export function CommandRules({
  policy,
  onSave,
}: {
  policy: ExecPolicy;
  onSave: (rules: CommandRule[]) => Promise<void>;
}) {
  const [pattern, setPattern] = useState("");
  const [action, setAction] = useState<RuleAction>("block");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const save = async (rules: CommandRule[]) => {
    setBusy(true);
    setError(null);
    try {
      await onSave(rules);
      return true;
    } catch (err) {
      setError(errorMessage(err));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!pattern.trim()) return;
    if (await save([...policy.rules, { pattern, action }])) setPattern("");
  };

  return (
    <div className="py-3">
      <div className="mb-1 text-[13px]">Your rules</div>
      <p className="mb-2 text-xs text-subtle-foreground">
        A rule matches a command and everything after it: <code className="font-mono">git push</code> also matches{" "}
        <code className="font-mono">git push origin main</code>. Rules only make agents ask more or do less; they never
        let a command skip approval, and they don't apply to commands you type yourself.
      </p>
      {policy.rules.length > 0 && (
        <ul className="mb-2 divide-y rounded-md border">
          {policy.rules.map((r, i) => (
            <li key={r.pattern} className="flex items-center gap-2 px-2.5 py-1.5">
              {r.action === "block" ? (
                <Ban className="size-3.5 shrink-0 text-destructive" aria-hidden />
              ) : (
                <Hand className="size-3.5 shrink-0 text-warning" aria-hidden />
              )}
              <code className="selectable min-w-0 flex-1 truncate font-mono text-xs">{r.pattern}</code>
              <Segmented
                label={`Action for ${r.pattern}`}
                value={r.action}
                options={ACTIONS}
                disabled={busy}
                onChange={(a) => void save(policy.rules.map((x, j) => (j === i ? { ...x, action: a } : x)))}
              />
              <Button
                size="icon"
                variant="ghost"
                disabled={busy}
                aria-label={`Remove rule ${r.pattern}`}
                title="Remove rule"
                onClick={() => void save(policy.rules.filter((_, j) => j !== i))}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form onSubmit={(e) => void add(e)} className="flex items-center gap-2">
        <input
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          placeholder="e.g. git push, npm publish, cat .env"
          aria-label="Command to match"
          spellCheck={false}
          className={cn(
            "h-7 min-w-0 flex-1 rounded-sm border border-border-strong bg-raised px-2 font-mono text-xs",
            "placeholder:font-sans placeholder:text-subtle-foreground",
          )}
        />
        <Segmented label="Action for the new rule" value={action} options={ACTIONS} onChange={setAction} disabled={busy} />
        <Button size="sm" type="submit" disabled={busy || !pattern.trim()}>
          Add rule
        </Button>
      </form>
      {error && (
        <p role="alert" className="mt-2 text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  );
}
