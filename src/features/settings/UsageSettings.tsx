import { Bot, MessagesSquare } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { ipc } from "@/core/ipc/client";
import { errorMessage } from "@/core/ipc/errors";
import type { UsagePeriod, UsageRow, UsageSummary } from "@/core/settings/types";
import { ConfirmAction, formatCount, Segmented } from "./controls";

const PERIODS: readonly { value: UsagePeriod; label: string }[] = [
  { value: "day", label: "24 hours" },
  { value: "week", label: "7 days" },
  { value: "month", label: "30 days" },
  { value: "all", label: "All" },
];

function compact(n: number): string {
  if (n < 10_000) return formatCount(n);
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 100_000 ? 1 : 0)}K`;
  return `${(n / 1_000_000).toFixed(n < 10_000_000 ? 2 : 1)}M`;
}

function money(usd: number): string {
  if (usd === 0) return "$0";
  if (usd < 0.01) return "<$0.01";
  return `$${usd.toFixed(2)}`;
}

function Cost({ usd, incomplete }: { usd: number | null; incomplete: boolean }) {
  if (usd === null) {
    return (
      <span className="text-subtle-foreground" title="No price is known for this model">
        —
      </span>
    );
  }
  return (
    <span title={incomplete ? "Some requests have no known price, so this is at least the real cost" : undefined}>
      {incomplete && "≥ "}
      {money(usd)}
    </span>
  );
}

function totals(rows: UsageRow[]) {
  const t = { requests: 0, input: 0, output: 0, cached: 0, cost: null as number | null, incomplete: false };
  for (const r of rows) {
    t.requests += r.requests;
    t.input += r.inputTokens;
    t.output += r.outputTokens + r.reasoningTokens;
    t.cached += r.cacheReadTokens;
    if (r.costUsd !== null) t.cost = (t.cost ?? 0) + r.costUsd;
    if (r.costIncomplete || r.costUsd === null) t.incomplete = true;
  }
  return t;
}

export function UsageSettings() {
  const available = ipc.isAvailable();
  const [period, setPeriod] = useState<UsagePeriod>("month");
  const [data, setData] = useState<UsageSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async (p: UsagePeriod) => {
    try {
      setData(await ipc.settings.usage(p));
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  useEffect(() => {
    if (available) void load(period);
  }, [available, load, period]);

  if (!available) return <p className="border-y py-3 text-xs text-subtle-foreground">Available in the desktop app.</p>;

  const rows = data?.rows ?? [];
  const t = totals(rows);
  return (
    <div>
      <div className="mb-2 flex items-center justify-between gap-4">
        <Segmented label="Period" value={period} options={PERIODS} onChange={setPeriod} />
        {data?.recordedSince && (
          <span className="text-2xs text-subtle-foreground">
            Recorded since {new Date(data.recordedSince).toLocaleDateString()}
          </span>
        )}
      </div>
      {error && (
        <p role="alert" className="py-2 text-xs text-destructive">
          {error}
        </p>
      )}
      {data && rows.length === 0 ? (
        <p className="border-y py-3 text-xs text-subtle-foreground">No usage in this period.</p>
      ) : (
        <div className="overflow-x-auto border-y">
          <table className="w-full text-xs">
            <thead className="text-2xs text-subtle-foreground">
              <tr className="border-b text-right [&>th]:py-1.5 [&>th]:font-medium">
                <th className="w-2/5 text-left">Model</th>
                <th>Requests</th>
                <th title="Input tokens as the provider reports them; some include cached tokens">Input</th>
                <th title="Tokens written, reasoning included">Output</th>
                <th title="Input tokens the provider read from its cache">Cached</th>
                <th>Est. cost</th>
              </tr>
            </thead>
            <tbody className="tabular-nums">
              {rows.map((r) => (
                <tr
                  key={`${r.providerId}/${r.modelId}/${r.source}`}
                  className="border-b border-border/60 text-right [&>td]:py-1.5"
                >
                  <td className="w-2/5 max-w-0 text-left">
                    <div className="flex items-center gap-1.5">
                      {r.source === "agent" ? (
                        <Bot className="size-3 shrink-0 text-primary/80" aria-label="Agent" />
                      ) : (
                        <MessagesSquare className="size-3 shrink-0 text-muted-foreground" aria-label="Chat" />
                      )}
                      <span className="truncate" title={r.modelId}>
                        {r.modelName ?? r.modelId}
                      </span>
                    </div>
                    <div className="truncate pl-[18px] text-2xs text-subtle-foreground">
                      {r.providerName ?? `${r.providerId} (removed)`} · {r.source === "agent" ? "Agent" : "Chat"}
                    </div>
                  </td>
                  <td>{formatCount(r.requests)}</td>
                  <td>{compact(r.inputTokens)}</td>
                  <td>{compact(r.outputTokens + r.reasoningTokens)}</td>
                  <td>{r.cacheReadTokens ? compact(r.cacheReadTokens) : "—"}</td>
                  <td>
                    <Cost usd={r.costUsd} incomplete={r.costIncomplete} />
                  </td>
                </tr>
              ))}
            </tbody>
            {rows.length > 1 && (
              <tfoot className="tabular-nums">
                <tr className="text-right font-medium [&>td]:py-1.5">
                  <td className="text-left">Total</td>
                  <td>{formatCount(t.requests)}</td>
                  <td>{compact(t.input)}</td>
                  <td>{compact(t.output)}</td>
                  <td>{t.cached ? compact(t.cached) : "—"}</td>
                  <td>
                    <Cost usd={t.cost} incomplete={t.incomplete} />
                  </td>
                </tr>
              </tfoot>
            )}
          </table>
        </div>
      )}
      <div className="mt-2 flex items-start justify-between gap-6">
        <p className="text-xs text-subtle-foreground">
          Counted from what each provider reports for chat answers and agent steps. Costs are estimates from the
          prices Relay knows (listed by providers such as OpenRouter) or the agent engine's own figure; models without
          a known price show —. Your provider's bill is the real number.
        </p>
        <ConfirmAction
          label="Clear…"
          question="Delete all usage history?"
          confirmLabel="Delete"
          disabled={!data || data.recordedSince === null}
          onConfirm={async () => {
            try {
              await ipc.settings.clear({ kind: "usage" });
            } catch (err) {
              setError(errorMessage(err));
            }
            await load(period);
          }}
        />
      </div>
    </div>
  );
}
