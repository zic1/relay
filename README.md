# Relay

A provider-agnostic desktop environment for building software with AI models and coding agents.

- Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Roadmap: [docs/ROADMAP.md](docs/ROADMAP.md)
- Decisions: [docs/adr/](docs/adr/)

## Prerequisites (Windows)

1. **Microsoft C++ Build Tools** with the "Desktop development with C++" workload.
2. **WebView2**: preinstalled on Windows 10/11.
3. **Rust** (stable, via rustup, MSVC toolchain).
4. **Node.js 22 LTS or newer**.

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Rustlang.Rustup
winget install --id OpenJS.NodeJS.LTS
```

## First run

```powershell
npm install
npm run tauri icon app-icon.svg   # generates src-tauri/icons (required by the Windows build)
npm run tauri dev
```

## Scripts

| Command | What it does |
|---|---|
| `npm run tauri dev` | Desktop app with hot reload |
| `npm run dev` | Frontend only in a browser (backend calls report "unavailable") |
| `npm run typecheck` | TypeScript project check |
| `npm run tauri build` | Release installer |
