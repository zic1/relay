import { TooltipProvider } from "@/components/ui/tooltip";
import { AgentArea } from "@/features/agent/AgentArea";
import { ConversationsArea } from "@/features/conversations/ConversationsArea";
import { OfficeArea } from "@/features/office/OfficeArea";
import { ProvidersArea } from "@/features/providers/ProvidersArea";
import { ReviewArea } from "@/features/review/ReviewArea";
import { SettingsArea } from "@/features/settings/SettingsArea";
import { WorkspaceArea } from "@/features/workspace/WorkspaceArea";
import { CommandsProvider } from "@/features/commands/CommandsProvider";
import { ProvidersProvider } from "@/features/providers/ProvidersProvider";
import { AppearanceProvider } from "@/features/settings/AppearanceProvider";
import { WorkspaceProvider } from "@/features/workspace/WorkspaceProvider";
import { ActivityRail } from "./ActivityRail";
import type { AreaId } from "./areas";
import { NavigationProvider, useNavigation } from "./navigation";
import { StatusBar } from "./StatusBar";
import { type AppInfoState, useAppInfo } from "./useAppInfo";

function renderArea(id: AreaId, appInfo: AppInfoState) {
  switch (id) {
    case "workspace":
      return <WorkspaceArea />;
    case "conversations":
      return <ConversationsArea />;
    case "agent":
      return <AgentArea />;
    case "review":
      return <ReviewArea />;
    case "office":
      return <OfficeArea />;
    case "providers":
      return <ProvidersArea />;
    case "settings":
      return <SettingsArea appInfo={appInfo} />;
  }
}

const AREA_ORDER: AreaId[] = ["workspace", "conversations", "agent", "review", "office", "providers", "settings"];

/** Areas stay mounted while hidden so their state survives switching (ADR-0003). */
function Areas({ appInfo }: { appInfo: AppInfoState }) {
  const { active } = useNavigation();
  return (
    <main className="relative flex min-w-0 flex-1 overflow-hidden rounded-tl-lg border-t border-l bg-background">
      {AREA_ORDER.map((id) => (
        <div key={id} hidden={id !== active} className="anim-fade flex h-full w-full">
          {renderArea(id, appInfo)}
        </div>
      ))}
    </main>
  );
}

export function AppShell() {
  const appInfo = useAppInfo();
  return (
    <TooltipProvider>
      <AppearanceProvider>
      <NavigationProvider>
        <WorkspaceProvider>
          <CommandsProvider>
            <ProvidersProvider>
              <div className="flex h-full flex-col bg-canvas">
                <div className="flex min-h-0 flex-1">
                  <ActivityRail />
                  <Areas appInfo={appInfo} />
                </div>
                <StatusBar appInfo={appInfo} />
              </div>
            </ProvidersProvider>
          </CommandsProvider>
        </WorkspaceProvider>
      </NavigationProvider>
      </AppearanceProvider>
    </TooltipProvider>
  );
}
