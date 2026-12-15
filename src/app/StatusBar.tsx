import { SquareTerminal } from "lucide-react";
import { useEffect, useState } from "react";
import type { EngineStatus } from "@/core/agent/types";
import type { WorkspaceId } from "@/core/workspace/types";
import { ipc } from "@/core/ipc/client";
import { useCommands } from "@/features/commands/CommandsProvider";
import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { cn } from "@/lib/utils";
import { modKeyLabel, useNavigation } from "./navigation";
import type { AppInfoState } from "./useAppInfo";

function Item({ children, className }: { children: React.ReactNode; className?: string }) {
  return <div className={cn("flex items-center gap-1.5 px-2", className)}>{children}</div>;
}

function Dot({ tone }: { tone: "idle" | "ok" | "error" }) {
  return (
    <span
      aria-hidden
      className={cn(
        "size-1.5 rounded-full",
        tone === "ok" && "bg-success",
        tone === "error" && "bg-destructive",
        tone === "idle" && "bg-subtle-foreground/60",
      )}
    />
  );
}

/** Toggles the commands panel; pending approvals stay visible here from any area. */
function CommandsItem() {
  const { panelOpen, setPanelOpen, pendingCount, runningCount } = useCommands();
  const { active, navigate } = useNavigation();
  const onClick = () => {
    if (active !== "workspace") {
      navigate("workspace");
      setPanelOpen(true);
    } else setPanelOpen((open) => !open);
  };
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={panelOpen && active === "workspace"}
      className={cn(
        "flex h-full items-center gap-1.5 px-2 hover:bg-white/[0.04] hover:text-foreground",
        pendingCount > 0 && "bg-warning/15 text-warning hover:text-warning",
      )}
      title={`Terminal (${modKeyLabel}+\`)`}
    >
      <SquareTerminal className="size-3" />
      {pendingCount > 0
        ? `${pendingCount} agent request${pendingCount === 1 ? "" : "s"} awaiting approval`
        : runningCount > 0
          ? `${runningCount} running`
          : "Terminal"}
    </button>
  );
}

/** The agent engine for the open workspace, as Rust reports it. */
function EngineItem({ workspaceId }: { workspaceId: WorkspaceId }) {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  useEffect(() => {
    if (!ipc.isAvailable()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    setStatus(null);
    ipc.agent.status(workspaceId).then((s) => !disposed && setStatus(s), () => undefined);
    void ipc.agent
      .onStatus((e) => e.workspaceId === workspaceId && setStatus(e.status))
      .then((u) => (disposed ? u() : (unlisten = u)), () => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [workspaceId]);
  if (!status) return null;
  const label: Record<EngineStatus["state"], string> = {
    missing: "Agent engine: not installed",
    stopped: "Agent engine: idle",
    starting: "Agent engine: starting…",
    ready: "Agent engine: ready",
    crashed: "Agent engine: stopped",
  };
  return (
    <Item>
      <Dot tone={status.state === "ready" ? "ok" : status.state === "crashed" || status.state === "missing" ? "error" : "idle"} />
      {label[status.state]}
    </Item>
  );
}

export function StatusBar({ appInfo }: { appInfo: AppInfoState }) {
  const { current } = useWorkspace();
  return (
    <footer
      className="flex h-6 shrink-0 items-center justify-between border-t bg-canvas text-2xs text-subtle-foreground"
      aria-label="Status"
    >
      <div className="flex h-full items-center">
        <Item>
          <Dot tone={current ? "ok" : "idle"} />
          {current ? current.name : "No workspace open"}
        </Item>
        {current && <CommandsItem />}
        {current && <EngineItem key={current.id} workspaceId={current.id} />}
      </div>
      <div className="flex items-center">
        {appInfo.status === "ready" && (
          <Item className="font-mono">
            <Dot tone="ok" />
            Relay {appInfo.info.version}
            {appInfo.info.debug && <span className="text-warning">dev</span>}
          </Item>
        )}
        {appInfo.status === "error" && (
          <Item>
            <Dot tone="error" />
            {appInfo.error.kind === "not-in-tauri" ? "Backend unavailable (browser preview)" : "Backend error"}
          </Item>
        )}
      </div>
    </footer>
  );
}
