import { AreaFrame } from "@/app/AreaFrame";
import { getArea } from "@/app/areas";
import type { AppInfoState } from "@/app/useAppInfo";

const SECTIONS: { title: string; milestone: string; summary: string }[] = [
  { title: "Appearance", milestone: "M7", summary: "Theme, density, fonts" },
  { title: "Permissions", milestone: "M4", summary: "Command approval rules and file access grants" },
  { title: "Models", milestone: "M2", summary: "Defaults and capability overrides" },
  { title: "Storage", milestone: "M1", summary: "Database location, history retention" },
  { title: "Usage", milestone: "M7", summary: "Tokens and estimated cost per provider" },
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
