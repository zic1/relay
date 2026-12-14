import { useWorkspace } from "@/features/workspace/WorkspaceProvider";
import { cn } from "@/lib/utils";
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

export function StatusBar({ appInfo }: { appInfo: AppInfoState }) {
  const { current } = useWorkspace();
  return (
    <footer
      className="flex h-6 shrink-0 items-center justify-between border-t bg-canvas text-2xs text-subtle-foreground"
      aria-label="Status"
    >
      <div className="flex items-center">
        <Item>
          <Dot tone={current ? "ok" : "idle"} />
          {current ? current.name : "No workspace open"}
        </Item>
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
