import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import type { AppInfoState } from "@/app/useAppInfo";
import { DefaultModels } from "@/features/providers/DefaultModels";
import { AppearanceSettings } from "./AppearanceSettings";
import { CommandPermissions } from "./CommandPermissions";
import { Section } from "./controls";
import { StorageSettings } from "./StorageSettings";
import { UsageSettings } from "./UsageSettings";

const NAV = [
  { id: "settings-appearance", label: "Appearance" },
  { id: "settings-models", label: "Default models" },
  { id: "settings-commands", label: "Agent commands" },
  { id: "settings-usage", label: "Usage" },
  { id: "settings-storage", label: "Storage" },
  { id: "settings-about", label: "About" },
] as const;

function Row({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-2">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="selectable font-mono text-xs">{value}</dd>
    </div>
  );
}

export function SettingsArea({ appInfo }: { appInfo: AppInfoState }) {
  const area = getArea("settings");
  return (
    <AreaFrame area={area}>
      <div className="mx-auto flex w-full max-w-4xl gap-10 px-8 py-8">
        <nav aria-label="Settings sections" className="sticky top-8 hidden w-36 shrink-0 self-start md:block">
          <ul className="space-y-0.5">
            {NAV.map((n) => (
              <li key={n.id}>
                <a
                  href={`#${n.id}`}
                  onClick={(e) => {
                    e.preventDefault();
                    document.getElementById(n.id)?.scrollIntoView({ block: "start" });
                  }}
                  className="block rounded-sm px-2 py-1 text-xs text-muted-foreground hover:bg-white/[0.04] hover:text-foreground"
                >
                  {n.label}
                </a>
              </li>
            ))}
          </ul>
        </nav>

        <div className="min-w-0 max-w-2xl flex-1">
          <Section id="settings-appearance" title="Appearance">
            <AppearanceSettings />
          </Section>

          <Section
            id="settings-models"
            title="Default models"
            description="Pick from the models of your providers. Capabilities are edited per model in Providers."
          >
            <DefaultModels />
          </Section>

          <Section
            id="settings-commands"
            title="Agent command permissions"
            description="Commands you type in the terminal run right away. Commands an agent asks for follow these rules and are recorded in the agent log. Either way, Relay runs them without a shell and only inside the open workspace."
          >
            <CommandPermissions />
          </Section>

          <Section id="settings-usage" title="Usage" description="Tokens used per model, from chat and agents.">
            <UsageSettings />
          </Section>

          <Section id="settings-storage" title="Storage" description="What Relay keeps on this computer.">
            <StorageSettings />
          </Section>

          <Section id="settings-about" title="About">
            <dl className="divide-y border-y">
              {appInfo.status === "loading" && <Row label="Status" value="Loading…" />}
              {appInfo.status === "error" && <Row label="Backend" value={appInfo.error.message} />}
              {appInfo.status === "ready" && (
                <>
                  <Row label="Version" value={appInfo.info.version} />
                  <Row label="Tauri" value={appInfo.info.tauriVersion} />
                  <Row label="Platform" value={`${appInfo.info.os} · ${appInfo.info.arch}`} />
                  <Row label="Build" value={appInfo.info.debug ? "debug" : "release"} />
                </>
              )}
            </dl>
          </Section>
        </div>
      </div>
    </AreaFrame>
  );
}
