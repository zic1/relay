import { SquareTerminal } from "lucide-react";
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
        <Item>Agent engine: not set up</Item>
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
