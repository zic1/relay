<p align="center">
  <img src="docs/images/banner.svg" alt="Relay — one desktop workspace for building software with any AI model" width="100%">
</p>

<p align="center">
  <b>A provider-agnostic desktop environment for coding with AI models and agents.</b><br>
  Bring your own models — hosted, local or self-hosted — and keep your code, keys and approvals on your machine.
</p>

<p align="center">
  <a href="#installation">Install</a> ·
  <a href="#using-relay">Use</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="LICENSE">MIT License</a>
</p>

> [!NOTE]
> Relay is in **early development (v0.1)**. Workspaces, a code editor, interactive terminals, AI chat, agents and change review work today; settings and installers come next. See the [roadmap](#roadmap) for exactly what exists.

<p align="center">
  <img src="docs/images/workspace.png" alt="Relay's workspace: a file explorer on the left and a Rust source file open in the editor" width="100%">
</p>

## Why Relay

AI coding tools tend to lock you into one company's models. Relay is built the other way around:

- **Any model.** Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter, local models through Ollama, or any OpenAI-compatible endpoint, all behind one interface.
- **Honest about capabilities.** Not every model can stream or call tools. Relay records what each model can actually do and only offers features that model supports.
- **You stay in control.** The app can only touch folders you explicitly open. Agents ask before running commands or changing files, and every action is logged.
- **Local first.** Projects stay on disk, API keys live in your operating system's credential store, and nothing is sent anywhere except to the model provider you choose.

## Features

### Available now

| | |
|---|---|
| **Workspaces** | Open any folder with the native folder picker. Recent workspaces are remembered, and you can revoke access to any of them. |
| **File explorer** | Lazy-loading tree that dims anything matched by `.gitignore`, and updates live when files change on disk. |
| **Editing** | Create, rename (F2), edit and save (Ctrl+S) files in an editor with line numbers, syntax highlighting, Tab / Shift+Tab indentation and auto-indent. Line endings stay as they were. Files changed by a terminal or another app reload by themselves; closing Relay with unsaved edits asks first. Deletes go to the Recycle Bin / Trash, never straight to oblivion. |
| **Conflict-safe saves** | If a file changes on disk while you're editing it, Relay stops and lets you discard your edits or overwrite, instead of silently clobbering either version. |
| **Sandboxed file access** | Every path is checked in Rust against the workspace root, after resolving symlinks. Path traversal, absolute paths and `.git` writes are refused. |
| **Terminal** | Open real shell tabs (PowerShell, cmd, or your `$SHELL`) in the panel under the workspace (<kbd>Ctrl</kbd>+<kbd>`</kbd>, new tab with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>`</kbd>). They start in the workspace folder and handle interactive programs, colours, resizing and <kbd>Ctrl</kbd>+<kbd>C</kbd>. Beside them, the **Commands** tab runs single commands without a shell and is where agent commands wait for your approval. |
| **Providers and models** | Connect Anthropic, OpenAI, Gemini, DeepSeek, OpenRouter, Ollama or any OpenAI-compatible endpoint. Test the connection, fetch the model list with what each model can do, add models by hand, correct capabilities, and pick default models for chat, agents and small tasks. API keys go straight to your operating system's credential store and can be replaced or removed, never read back. |
| **Conversations** | Chat with any connected model about your project (<kbd>Ctrl</kbd>+<kbd>2</kbd>). Answers stream in as they are written; stop one, regenerate it, or edit an earlier message and ask again. Switch models mid-conversation without losing history, and give each conversation standing instructions. Long conversations are trimmed to fit the model's context window, oldest messages first, and the answer tells you so. Code blocks are highlighted and copyable. Attach files from the workspace as context: only the files you pick are sent, only to the model you chose, and Relay warns you about files that look like they hold secrets. History stays on your computer. |
| **Agents** | Give a task to an agent (<kbd>Ctrl</kbd>+<kbd>3</kbd>) running on any model you connected that can call tools. It reads the workspace on its own; every file change appears as a diff you apply or reject, and every command it wants to run shows exactly what it is, where it runs and how risky it is (read-only, write, network or destructive). Stop it at any time. The action log lists each request, decision and command result. Powered by [OpenCode](https://github.com/anomalyco/opencode), run and locked down by Relay. |
| **Change review** | See what changed before you commit (<kbd>Ctrl</kbd>+<kbd>4</kbd>): staged and unstaged files from the workspace's Git repository, as unified or side-by-side diffs. Stage, unstage or discard a whole file or a single hunk; discards ask first and can be undone right after. Edits you approved for an agent are listed under the prompt that caused them. Git is read with libgit2, so reviewing a repository never runs its hooks or configured programs. |
| **Settings** | Make the interface and the code font bigger or smaller and turn off animations. Add rules that make agents always ask before a command (say `git push`) or never run it; rules can only make things stricter. See how many tokens each model used in chat and agents, with an estimated cost where the price is known. See what Relay stores, clear old agent logs and usage history, and compact the database. |
| **Relay Office** | A small pixel-art studio (<kbd>Ctrl</kbd>+<kbd>6</kbd>) where agents are characters: they type at their desks, think, take notes, walk over to talk and celebrate finished tasks. Click one to see its task, model and recent activity, send it to another room, or change how it looks. Agents with a real session show their live activity; the others are simulated, and the office says which. |

### Coming next

Accessibility work, a keyboard map, first-run onboarding, signed installers and auto-update (M10).

Areas that aren't built yet say so plainly in the app. Relay never shows buttons that only pretend to work.

## Installation

### Download (Windows)

Grab the latest installer from the [Releases page](https://github.com/zic1/relay/releases/latest):

- **`Relay_<version>_x64-setup.exe`**: recommended; installs for your user account only, without admin rights.
- **`Relay_<version>_x64_en-US.msi`**: for system-wide or managed installs.

> [!IMPORTANT]
> The installers are not code-signed yet, so Windows SmartScreen will warn that the publisher is unknown. Choose **More info → Run anyway** if you trust this repository. Each release lists SHA-256 checksums so you can verify your download.

### Build from source

Relay is developed and tested on **Windows 10/11**. macOS and Linux are supported by the stack but have no prebuilt installers and haven't been tested yet, so build from source there.

#### 1. Prerequisites

| Tool | Version | Notes |
|---|---|---|
| [Node.js](https://nodejs.org) | 22 LTS or newer | |
| [Rust](https://rustup.rs) | 1.91 or newer | Install with rustup |
| Platform build tools | — | See below |

**Windows** — install the C++ build tools ("Desktop development with C++" workload). WebView2 ships with Windows 10/11.

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Rustlang.Rustup
winget install --id OpenJS.NodeJS.LTS
```

**macOS / Linux** — follow the [Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/) (Xcode Command Line Tools on macOS; WebKitGTK and friends on Linux).

#### 2. Run it

```bash
git clone https://github.com/zic1/relay.git
cd relay
npm install
npm run fetch:opencode
npm run tauri dev
```

`fetch:opencode` downloads the agent engine ([OpenCode](https://github.com/anomalyco/opencode) 2.5.1) and checks it against a pinned SHA-256 before installing it into `src-tauri/binaries/`. It is needed once before building. Windows x64 is pinned today.

The first launch compiles the Rust backend and takes a few minutes; later launches start in seconds.

#### 3. Build an installer (optional)

```bash
npm run tauri build
```

Installers are written to `src-tauri/target/release/bundle/`.

## Using Relay

1. **Open a project.** In the Workspace area, click **Open folder…** and pick your project. Choosing a folder is what grants Relay access to it, and only to it.
2. **Browse and edit.** Click files in the explorer to open them. Edits are marked with a dot until you save.
3. **Manage files.** Use the explorer toolbar to create files and folders, or hover a row for rename and delete.
4. **Switch projects.** Close the workspace (✕ in the explorer header) to return to your recent list. Hover a recent project and click ✕ to remove Relay's access; your files are never touched.

### Using the terminal

1. Open the panel from the status bar or with <kbd>Ctrl</kbd>+<kbd>`</kbd>, then click **+** (or press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>`</kbd>) for a new terminal. It starts in the workspace folder with your usual shell.
2. Use it like any terminal: interactive programs, pipes, history and colours work. <kbd>Ctrl</kbd>+<kbd>C</kbd> interrupts (or copies, when text is selected); <kbd>Ctrl</kbd>+<kbd>V</kbd> pastes.
3. Open more tabs with **+**; switch with a click or the arrow keys. Closing a tab ends its shell and everything it started. When a shell exits, its tab shows the exit code and keeps the output.

What you type in a terminal runs with your own rights, as in any terminal, so take the same care. Agents can't use these terminals.

### Running single commands

The **Commands** tab runs one command at a time directly, without a shell, and is where agent requests wait for approval. Type a command such as `git status` and press <kbd>Enter</kbd>; Relay warns you while typing if it's something it won't run. Pipes (`|`), `&&` and redirection aren't available there; use a terminal tab instead. In **Settings → Agent command permissions** you choose whether read-only agent commands need your approval and set the default timeout.

### Chat or agent?

**Conversations** are for talking: the model sees your messages, the instructions you set and the files you attach, and nothing else. It has no tools, can't run commands and can't change your workspace.

**Agents** are for doing: an agent explores the workspace on its own and proposes edits and commands, each of which you approve. Use it when you want work done in the project rather than an answer.

### Chatting

1. Open **Conversations**, click **New conversation** and choose a model in the header.
2. Type a message: <kbd>Enter</kbd> sends, <kbd>Shift</kbd>+<kbd>Enter</kbd> adds a line. **Attach files** adds workspace files as context.
3. **Stop** ends an answer and keeps what arrived. **Regenerate** asks again for the last answer; **Retry** does the same for a failed one.
4. Hover one of your messages and click **Edit** to change it and ask again from there; the messages after it are removed.
5. **Instructions** in the header sets text sent with every message as the model's system prompt, such as "answer briefly".

### Working with an agent

1. Connect a provider and pick a model that can call tools (Providers area).
2. Open the **Agent** area, choose the model and click **New agent session**. The first session starts the agent engine for this workspace.
3. Describe the task. The agent reads files on its own. A proposed file change appears as a diff with **Apply change** / **Reject**; a command appears with its classification and **Approve and run** / **Reject**. Read-only commands follow your setting in **Settings → Agent command permissions**.
4. Press **Stop** to end the turn; anything still waiting for approval is rejected. **Action log** shows every request, decision and command result for the session.

The agent can't use a shell, reach files outside the workspace or write inside `.git`. It talks only to the provider of the model you chose, with the key Relay passes to that one engine process.

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | Workspace, Conversations, Agent, Review, Providers, Office |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save the open file |
| <kbd>Ctrl</kbd>+<kbd>`</kbd> | Show or hide the terminal panel |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>`</kbd> | New terminal |
| <kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Tab</kbd> | In the editor: indent / outdent the selected lines |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Previous / next command in the Commands field |
| <kbd>F2</kbd> | Rename the selected file or folder |
| <kbd>Delete</kbd> | Move the selected item to the Recycle Bin / Trash (asks first) |
| <kbd>Enter</kbd> / <kbd>Esc</kbd> | Confirm / cancel a name you're typing |
| <kbd>Space</kbd> / <kbd>Esc</kbd> | In the Office: pause or resume / deselect the agent |

On macOS, use <kbd>⌘</kbd> in place of <kbd>Ctrl</kbd>.

## Security model

Relay is designed so a mistake, a misbehaving model or a compromised web page can't reach beyond what you allowed:

- **Explicit workspaces.** The UI can't send absolute paths at all. A folder becomes accessible only when you pick it in the native dialog.
- **Scoped paths, checked in Rust.** Every path is resolved (symlinks included) and must stay inside the workspace root. `..`, drive letters and Windows alternate data streams are rejected outright.
- **No raw filesystem or shell access from the UI.** Tauri's general-purpose `fs` and `shell` plugins aren't exposed; the UI can only call Relay's own narrow commands. A strict Content Security Policy blocks remote scripts.
- **Secrets in the OS keychain.** API keys go to Windows Credential Manager, macOS Keychain or the Secret Service, never to Relay's database, logs or the UI. Relay sends a key only over HTTPS (or to a server on your own computer), never follows redirects with it, and scrubs it from error messages.
- **Approved agent commands.** Agent commands run without a shell, only inside the open workspace. Anything an agent asks to run that can change files, use the network or delete data waits for your approval, destructive commands are confirmed again in a system dialog, and every agent request lands in a redacted log. Your own rules can make an agent ask first or block a command, never skip approval.
- **Terminals are yours alone.** Only you can open a terminal or type into one; agents have no access to them. Relay chooses the shell and starts it in the workspace folder, never with more rights than Relay itself has (an administrator Relay is labelled), and without Relay's engine settings in its environment. Provider keys are never in that environment. Closing the tab, the workspace or Relay ends the shell and everything it started.
- **A locked-down agent engine.** The engine runs as a separate process per workspace, bound to 127.0.0.1 with a random password, a cleared environment and its own private config folders. Its config holds no keys (they're passed to that process only) and allows only the providers you set up. Its shell tool is disabled; commands go through Relay's approval service instead, and every file change waits for you.

The full reasoning is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and the [decision records](docs/adr/).

## Roadmap

| Milestone | Scope | Status |
|---|---|---|
| **M0** | App shell, navigation, architecture and interfaces | ✅ Done |
| **M1** | Workspaces, scoped file access, explorer, editor | ✅ Done |
| **M2** | Command execution: terminal, agent approvals, timeouts and an audit log | ✅ Done |
| **M3** | Providers and models, keychain-backed API keys | ✅ Done |
| **M4** | Conversations: streaming chat with project context | ✅ Done |
| **M5** | Agent mode via [OpenCode](https://github.com/anomalyco/opencode), with approvals and an action log | ✅ Done |
| **M6** | Real AI conversations: context limits, instructions, edit and regenerate, highlighted code | ✅ Done |
| **M7** | Interactive terminals and a better editor: PTY shells, highlighting, live reload, close guard | ✅ Done |
| **M8** | Change review: Git diffs, stage/discard per file and hunk, agent edits per turn | ✅ Done |
| **M9** | Settings: appearance, agent command rules, token usage per model, storage cleanup | ✅ Done |
| **M10** | Accessibility, keyboard map, onboarding, installers, signing and auto-update | Planned |

Details per milestone are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Tech stack

- **Desktop:** [Tauri 2](https://v2.tauri.app) with a Rust backend
- **UI:** React 19, TypeScript, Vite, Tailwind CSS v4, shadcn/ui-style components, Lucide icons
- **Storage:** SQLite for app data, the OS credential store for secrets
- **Agent engine:** OpenCode 2.5.1 as a sidecar, supervised by Rust, behind a replaceable interface

## Development

| Command | What it does |
|---|---|
| `npm run fetch:opencode` | Download and verify the pinned agent engine (once) |
| `npm run tauri dev` | Desktop app with hot reload |
| `npm run dev` | UI only, in a browser (backend features show as unavailable) |
| `npm run typecheck` | TypeScript check |
| `npm run build` | Production build of the UI |
| `cargo test` (in `src-tauri/`) | Rust tests: path scoping, file operations, database |
| `cargo clippy --all-targets -- -D warnings` (in `src-tauri/`) | Rust lints |

```
relay/
├─ src/                 React UI
│  ├─ app/              shell, navigation, status bar
│  ├─ features/         one folder per area (workspace, conversations, agent, …)
│  ├─ core/             framework-free domain types and the typed IPC client
│  └─ components/ui/    UI primitives
├─ src-tauri/           Rust backend
│  └─ src/
│     ├─ commands/      IPC commands exposed to the UI
│     ├─ workspace/     path scoping, file operations, watcher, registry
│     └─ db/            SQLite and migrations
└─ docs/                architecture, roadmap, decision records
```

## License

Relay is released under the [MIT License](LICENSE).
