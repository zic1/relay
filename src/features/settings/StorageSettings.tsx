import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { Cleanup, StorageInfo } from "@/core/settings/types";
import { ConfirmAction, formatBytes, formatCount } from "./controls";

function Stat({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-1.5">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="text-xs tabular-nums">{value}</dd>
    </div>
  );
}

function CleanupRow({
  title,
  description,
  count,
  onClear,
  allowOld = true,
}: {
  title: string;
  description: string;
  count: number;
  onClear: (olderThanDays: number | null) => Promise<void>;
  allowOld?: boolean;
}) {
  return (
    <div className="flex items-start justify-between gap-6 py-3">
      <div>
        <div className="text-[13px]">
          {title} <span className="text-xs text-subtle-foreground tabular-nums">· {formatCount(count)}</span>
        </div>
        <div className="text-xs text-subtle-foreground">{description}</div>
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1.5">
        {allowOld && (
          <ConfirmAction
            label="Older than 30 days…"
            question="Delete records older than 30 days?"
            confirmLabel="Delete"
            disabled={count === 0}
            onConfirm={() => onClear(30)}
          />
        )}
        <ConfirmAction
          label="All…"
          question="Delete all of them? This can't be undone."
          confirmLabel="Delete all"
          disabled={count === 0}
          onConfirm={() => onClear(null)}
        />
      </div>
    </div>
  );
}

export function StorageSettings() {
  const available = ipc.isAvailable();
  const [info, setInfo] = useState<StorageInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [compacting, setCompacting] = useState(false);

  const load = useCallback(async () => {
    try {
      setInfo(await ipc.settings.storage());
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  useEffect(() => {
    if (available) void load();
  }, [available, load]);

  const clear = async (what: Cleanup) => {
    setNotice(null);
    try {
      const n = await ipc.settings.clear(what);
      setNotice(`Deleted ${formatCount(n)} record${n === 1 ? "" : "s"}. Compact the database to give the space back.`);
    } catch (err) {
      setError(errorMessage(err));
    }
    await load();
  };

  if (!available) return <p className="border-y py-3 text-xs text-subtle-foreground">Available in the desktop app.</p>;
  if (!info) {
    return (
      <p className="border-y py-3 text-xs text-subtle-foreground" role={error ? "alert" : undefined}>
        {error ?? "Loading…"}
      </p>
    );
  }

  const c = info.counts;
  return (
    <div>
      <dl className="divide-y border-y">
        <Stat label="Data folder" value={<span className="selectable font-mono break-all">{info.dataDir}</span>} />
        <Stat label="Database" value={formatBytes(info.databaseBytes)} />
        <Stat label="Agent engine data" value={formatBytes(info.engineBytes)} />
        <Stat
          label="Conversations"
          value={`${formatCount(c.conversations)} · ${formatCount(c.messages)} messages · ${formatBytes(c.attachmentBytes)} of attachments`}
        />
        <Stat label="Agent sessions" value={`${formatCount(c.agentSessions)} · ${formatCount(c.agentActions)} logged actions`} />
      </dl>
      <p className="mt-2 mb-1 text-xs text-subtle-foreground">
        API keys aren't here: they're in your system's credential store. Conversations and agent sessions are deleted
        where you see them. Below are the records that only grow.
      </p>
      <div className="divide-y border-y">
        <CleanupRow
          title="Agent command log"
          description="Commands agents ran or asked to run, with their output. Commands still waiting or running are kept."
          count={c.commandRuns}
          onClear={(d) => clear({ kind: "command-log", olderThanDays: d })}
        />
        <CleanupRow
          title="Agent change records"
          description="The approved agent edits shown in Review, grouped by prompt."
          count={c.agentChanges}
          onClear={(d) => clear({ kind: "agent-changes", olderThanDays: d })}
        />
        <CleanupRow
          title="Usage history"
          description="The token counts behind Usage."
          count={c.usageEvents}
          allowOld={false}
          onClear={() => clear({ kind: "usage" })}
        />
        <div className="flex items-center justify-between gap-6 py-3">
          <div>
            <div className="text-[13px]">Compact database</div>
            <div className="text-xs text-subtle-foreground">Gives the space of deleted records back to the disk.</div>
          </div>
          <Button
            size="sm"
            disabled={compacting}
            onClick={async () => {
              setCompacting(true);
              setNotice(null);
              try {
                await ipc.settings.compact();
                setNotice("Database compacted.");
              } catch (err) {
                setError(errorMessage(err));
              } finally {
                setCompacting(false);
                await load();
              }
            }}
          >
            {compacting ? "Compacting…" : "Compact"}
          </Button>
        </div>
      </div>
      {notice && (
        <p role="status" className="mt-2 text-xs text-muted-foreground">
          {notice}
        </p>
      )}
      {error && (
        <p role="alert" className="mt-2 text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  );
}
