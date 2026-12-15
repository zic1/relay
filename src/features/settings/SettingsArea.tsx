import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import type { AppInfoState } from "@/app/useAppInfo";
import { DefaultModels } from "@/features/providers/DefaultModels";
import { CommandPermissions } from "./CommandPermissions";

const SECTIONS: { title: string; milestone: string; summary: string }[] = [
  { title: "Appearance", milestone: "M9", summary: "Theme, density, fonts" },
  { title: "Storage", milestone: "M9", summary: "Database location, history retention" },
  { title: "Usage", milestone: "M9", summary: "Tokens and estimated cost per provider" },
];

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
      <div className="mx-auto w-full max-w-2xl px-8 py-8">
        <h2 className="mb-1 text-xs font-medium uppercase tracking-wider text-subtle-foreground">About</h2>
        <dl className="mb-10 divide-y border-y">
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

        <h2 className="mb-1 text-xs font-medium uppercase tracking-wider text-subtle-foreground">Default models</h2>
        <p className="mb-2 text-xs text-subtle-foreground">
          Pick from the models of your providers. Capabilities are edited per model in Providers.
        </p>
        <div className="mb-10">
          <DefaultModels />
        </div>

        <h2 className="mb-1 text-xs font-medium uppercase tracking-wider text-subtle-foreground">Agent command permissions</h2>
        <p className="mb-2 text-xs text-subtle-foreground">
          Commands you type in the terminal run right away. Commands an agent asks for follow these rules and are
          recorded in the agent log. Either way, Relay runs them without a shell and only inside the open workspace.
        </p>
        <div className="mb-10">
          <CommandPermissions />
        </div>

        <h2 className="mb-1 text-xs font-medium uppercase tracking-wider text-subtle-foreground">Coming next</h2>
        <ul className="divide-y border-y">
          {SECTIONS.map((s) => (
            <li key={s.title} className="flex items-center justify-between py-2.5">
              <div>
                <div>{s.title}</div>
                <div className="text-xs text-subtle-foreground">{s.summary}</div>
              </div>
              <span className="font-mono text-2xs text-subtle-foreground">{s.milestone}</span>
            </li>
          ))}
        </ul>
      </div>
    </AreaFrame>
  );
}
