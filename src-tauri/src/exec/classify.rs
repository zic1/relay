//! Classifies a parsed command by what it can do, and explains it in plain words.
//!
//! Rules are deliberately conservative: unknown programs are `Write` (they always ask), and
//! anything that would hide the real command (shells, privilege escalation) or reach beyond
//! the workspace is `Blocked`.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use super::parse::ParsedCommand;

/// Ordered by severity; `Blocked` can never run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Risk {
    Read,
    Write,
    Network,
    Destructive,
    Blocked,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Read => "read",
            Risk::Write => "write",
            Risk::Network => "network",
            Risk::Destructive => "destructive",
            Risk::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Classification {
    pub risk: Risk,
    /// What the command is expected to do, in one or two sentences.
    pub summary: String,
    /// Why it got this classification (each item is one finding).
    pub reasons: Vec<String>,
}

struct Builder {
    risk: Risk,
    summary: String,
    reasons: Vec<String>,
}

impl Builder {
    fn new(risk: Risk, summary: impl Into<String>) -> Self {
        Self {
            risk,
            summary: summary.into(),
            reasons: Vec::new(),
        }
    }
    fn because(mut self, reason: impl Into<String>) -> Self {
        self.reasons.push(reason.into());
        self
    }
    /// Raise (never lower) the risk and record why.
    /// A reason that raises the risk goes first: it is the one that decided the outcome.
    fn raise(&mut self, risk: Risk, reason: impl Into<String>) {
        if risk > self.risk {
            self.risk = risk;
            self.reasons.insert(0, reason.into());
        } else {
            self.reasons.push(reason.into());
        }
    }
    fn build(self) -> Classification {
        Classification {
            risk: self.risk,
            summary: self.summary,
            reasons: self.reasons,
        }
    }
}

/// Lower-case program name without directory or Windows executable extension.
pub fn program_stem(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com", ".ps1"] {
        if let Some(stripped) = name.strip_suffix(ext) {
            return stripped.to_string();
        }
    }
    name
}

fn has_flag(args: &[String], flags: &[&str]) -> bool {
    args.iter().any(|a| flags.contains(&a.as_str()))
}

/// Short flag clusters like `-rf` contain `f`.
fn has_short(args: &[String], letter: char) -> bool {
    args.iter()
        .any(|a| a.starts_with('-') && !a.starts_with("--") && a[1..].contains(letter))
}

fn first_positional(args: &[String]) -> Option<&str> {
    args.iter()
        .map(String::as_str)
        .find(|a| !a.starts_with('-'))
}

fn positional_count(args: &[String]) -> usize {
    args.iter().filter(|a| !a.starts_with('-')).count()
}

const SHELLS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "wsl",
    "nu",
    "xonsh",
];
const ELEVATION: &[&str] = &["sudo", "doas", "su", "runas", "gsudo", "pkexec"];
const INDIRECTION: &[&str] = &[
    "env", "xargs", "nohup", "start", "exec", "timeout", "time", "watch", "nice", "strace",
];
const SYSTEM: &[&str] = &[
    "format",
    "diskpart",
    "mkfs",
    "dd",
    "shutdown",
    "reboot",
    "halt",
    "poweroff",
    "reg",
    "regedit",
    "bcdedit",
    "sc",
    "net",
    "netsh",
    "takeown",
    "icacls",
    "cacls",
    "cipher",
    "vssadmin",
    "wmic",
    "schtasks",
    "crontab",
    "systemctl",
    "launchctl",
    "setx",
    "chown",
    "chgrp",
    "mount",
    "umount",
];
const CMD_BUILTINS: &[&str] = &[
    "dir", "type", "del", "erase", "copy", "move", "ren", "rename", "rd", "md", "cls", "set",
];
const READ_PROGRAMS: &[&str] = &[
    "ls",
    "cat",
    "head",
    "tail",
    "less",
    "more",
    "wc",
    "pwd",
    "echo",
    "which",
    "where",
    "whoami",
    "date",
    "tree",
    "grep",
    "rg",
    "ag",
    "diff",
    "stat",
    "file",
    "du",
    "df",
    "uname",
    "hostname",
    "printenv",
    "sort",
    "uniq",
    "cut",
    "basename",
    "dirname",
    "realpath",
    "readlink",
    "sha256sum",
    "md5sum",
    "certutil",
    "fc",
    "findstr",
];
const NETWORK_PROGRAMS: &[&str] = &[
    "curl",
    "wget",
    "ssh",
    "scp",
    "sftp",
    "rsync",
    "ftp",
    "tftp",
    "telnet",
    "nc",
    "ncat",
    "netcat",
    "ping",
    "nslookup",
    "dig",
    "traceroute",
    "tracert",
    "invoke-webrequest",
    "iwr",
    "irm",
    "gh",
    "npx",
    "pnpx",
    "bunx",
    "kubectl",
    "helm",
    "terraform",
    "aws",
    "az",
    "gcloud",
    "vercel",
    "netlify",
];

pub fn classify(cmd: &ParsedCommand, cwd: &Path, root: &Path) -> Classification {
    let stem = program_stem(&cmd.program);
    let args = &cmd.args;
    let mut b = rules(&stem, &cmd.program, args);

    // Version/help probes are harmless whatever the program (unless it's already blocked).
    if b.risk != Risk::Blocked
        && args.len() == 1
        && matches!(
            args[0].as_str(),
            "--version" | "-V" | "version" | "--help" | "-h" | "help"
        )
    {
        b = Builder::new(
            Risk::Read,
            format!("Prints {}'s version or help text.", cmd.program),
        )
        .because("version/help flag only");
    }

    // Path arguments must stay inside the workspace, whatever the program.
    for value in path_candidates(cmd) {
        if let Some(why) = escapes_workspace(value, cwd, root) {
            b.raise(Risk::Blocked, why);
        }
    }
    b.build()
}

fn rules(stem: &str, program: &str, args: &[String]) -> Builder {
    use Risk::*;
    let sub = first_positional(args).unwrap_or("");

    if SHELLS.contains(&stem) {
        return Builder::new(Blocked, format!("Starts the {program} shell."))
            .because("shells can run any command, which would hide it from Relay's checks. Run the program directly instead.");
    }
    if ELEVATION.contains(&stem) {
        return Builder::new(
            Blocked,
            format!("Runs a command with elevated privileges via {program}."),
        )
        .because("privilege escalation is never allowed");
    }
    if INDIRECTION.contains(&stem) {
        return Builder::new(Blocked, format!("Runs another command through {program}."))
            .because("wrappers that launch other commands would hide them from Relay's checks; run the inner command directly");
    }
    if SYSTEM
        .iter()
        .any(|s| stem == *s || stem.starts_with("mkfs."))
    {
        return Builder::new(
            Blocked,
            format!("Changes system configuration with {program}."),
        )
        .because("affects your computer outside the workspace");
    }
    if CMD_BUILTINS.contains(&stem) {
        let risk = match stem {
            "del" | "erase" | "rd" => Destructive,
            "copy" | "move" | "ren" | "rename" | "md" | "set" => Write,
            _ => Read,
        };
        return Builder::new(risk, format!("`{program}` is a cmd.exe built-in command.")).because(
            "built-ins only exist inside cmd.exe, which Relay doesn't run; this will fail to start",
        );
    }

    match stem {
        "git" => git(sub, args),
        "npm" | "pnpm" | "yarn" | "bun" => package_manager(stem, sub, args),
        "cargo" => cargo(sub, args),
        "pip" | "pip3" | "uv" | "poetry" => pip(stem, sub),
        "node" | "python" | "python3" | "py" | "deno" | "ruby" | "perl" | "php" | "tsx"
        | "ts-node" => {
            if args.iter().any(|a| a == "-m")
                && args.iter().any(|a| a == "pip")
                && args.iter().any(|a| a == "install")
            {
                return Builder::new(Network, "Installs Python packages with pip.")
                    .because("downloads packages from the internet");
            }
            Builder::new(Write, format!("Runs a {program} script or inline code."))
                .because("scripts can do anything your user account can, including changing files")
        }
        "go" => match sub {
            "version" | "env" | "list" | "vet" | "doc" => {
                Builder::new(Read, format!("Inspects the Go project (go {sub})."))
            }
            "get" | "install" => Builder::new(Network, format!("Downloads Go modules (go {sub})."))
                .because("fetches code from the internet"),
            "mod" if args.iter().any(|a| a == "download" || a == "tidy") => {
                Builder::new(Network, "Downloads or tidies Go module dependencies.")
                    .because("fetches modules from the internet")
            }
            "clean" => Builder::new(Destructive, "Deletes Go build and cache files.")
                .because("removes files"),
            _ => Builder::new(
                Write,
                format!("Runs `go {sub}`, which can build, test or run code."),
            )
            .because("writes build output and can execute project code"),
        },
        "rm" | "rmdir" | "unlink" | "shred" | "remove-item" | "trash" => {
            let mut b = Builder::new(Destructive, format!("Deletes {}.", describe_targets(args)))
                .because("deletes files or folders");
            if has_short(args, 'r') || has_short(args, 'R') || has_flag(args, &["--recursive"]) {
                b = b.because("recursive: removes everything inside the listed folders");
            }
            if has_short(args, 'f') || has_flag(args, &["--force"]) {
                b = b.because("forced: skips confirmation and ignores missing files");
            }
            b
        }
        "mv" => Builder::new(
            Write,
            format!("Moves or renames {}.", describe_targets(args)),
        )
        .because("changes file locations; can overwrite existing files"),
        "cp" => Builder::new(Write, format!("Copies {}.", describe_targets(args)))
            .because("creates or overwrites files"),
        "mkdir" | "touch" | "ln" | "chmod" | "tee" | "truncate" => {
            let risk = if stem == "truncate" {
                Destructive
            } else {
                Write
            };
            Builder::new(
                risk,
                format!("Runs {program} on {}.", describe_targets(args)),
            )
            .because("creates or changes files")
        }
        "find" => {
            if has_flag(args, &["-exec", "-execdir", "-ok", "-okdir"]) {
                Builder::new(Blocked, "Finds files and runs a command on each one.")
                    .because("-exec runs other commands, hiding them from Relay's checks")
            } else if has_flag(args, &["-delete"]) {
                Builder::new(Destructive, "Finds files and deletes them.")
                    .because("-delete removes every match")
            } else {
                Builder::new(Read, "Searches for files by name or attributes.")
            }
        }
        "sed" if has_short(args, 'i') || args.iter().any(|a| a.starts_with("--in-place")) => {
            Builder::new(Write, "Edits files in place with sed.").because("rewrites file contents")
        }
        "sed" | "awk" | "jq" => Builder::new(
            Read,
            format!("Transforms text with {program} and prints the result."),
        ),
        "tar" | "zip" | "unzip" | "7z" => Builder::new(
            Write,
            format!("Creates or extracts archives with {program}."),
        )
        .because("writes files"),
        "make" | "just" | "cmake" | "ninja" | "gradle" | "gradlew" | "mvn" | "dotnet"
        | "msbuild" | "tsc" | "vite" | "webpack" | "jest" | "vitest" | "pytest" | "eslint"
        | "prettier" | "biome" | "rustc" | "gcc" | "clang" => {
            if matches!(sub, "restore" | "install") {
                return Builder::new(
                    Network,
                    format!("Restores dependencies with {program} {sub}."),
                )
                .because("downloads packages");
            }
            Builder::new(Write, format!("Runs the {program} build or test tool."))
                .because("writes build output and can execute project code")
        }
        "docker" | "podman" => match sub {
            "ps" | "images" | "logs" | "inspect" | "version" | "info" => {
                Builder::new(Read, format!("Inspects containers ({program} {sub})."))
            }
            "pull" | "push" | "login" | "build" => Builder::new(
                Network,
                format!("{program} {sub} talks to a container registry."),
            )
            .because("network access"),
            "rm" | "rmi" | "prune" | "system" | "volume" => Builder::new(
                Destructive,
                format!("Removes containers, images or volumes ({program} {sub})."),
            )
            .because("deletes data"),
            _ => Builder::new(Write, format!("Runs `{program} {sub}`."))
                .because("containers can change files and reach the network"),
        },
        s if READ_PROGRAMS.contains(&s) => Builder::new(
            Read,
            format!("Reads information and prints it ({program})."),
        )
        .because("doesn't change files"),
        s if NETWORK_PROGRAMS.contains(&s) => {
            Builder::new(Network, format!("Connects to the network using {program}."))
                .because("can send or download data over the internet")
        }
        _ => Builder::new(
            Write,
            format!("Runs `{program}`, which Relay doesn't recognise."),
        )
        .because("unknown programs may read, change or delete files, so Relay always asks"),
    }
}

fn describe_targets(args: &[String]) -> String {
    let targets: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with('-'))
        .collect();
    match targets.as_slice() {
        [] => "nothing (no paths given)".to_string(),
        [one] => format!("`{one}`"),
        many => format!(
            "{} paths: {}",
            many.len(),
            many.iter()
                .map(|t| format!("`{t}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn git(sub: &str, args: &[String]) -> Builder {
    use Risk::*;
    let rest: Vec<String> = args
        .iter()
        .skip_while(|a| a.as_str() != sub)
        .skip(1)
        .cloned()
        .collect();
    match sub {
        "" => Builder::new(Read, "Prints git usage."),
        "status" | "log" | "diff" | "show" | "rev-parse" | "ls-files" | "blame" | "describe"
        | "shortlog" | "grep" | "ls-tree" | "cat-file" | "show-ref" | "reflog" | "help"
        | "version" | "whatchanged" | "range-diff" => {
            Builder::new(Read, format!("Shows repository information (git {sub})."))
                .because("read-only git command")
        }
        "branch" => {
            if has_flag(&rest, &["-D", "--delete", "-d"])
                || (has_flag(&rest, &["--force", "-f"]) && positional_count(&rest) > 0)
            {
                Builder::new(Destructive, "Deletes or force-moves a git branch.")
                    .because("unmerged commits on a deleted branch can be lost")
            } else if positional_count(&rest) > 0 || has_flag(&rest, &["-m", "-M", "-c", "-C"]) {
                Builder::new(Write, "Creates or renames a git branch.")
                    .because("changes repository refs")
            } else {
                Builder::new(Read, "Lists git branches.")
            }
        }
        "tag" => {
            if has_flag(&rest, &["-d", "--delete"]) {
                Builder::new(Destructive, "Deletes a git tag.").because("removes a ref")
            } else if positional_count(&rest) > 0 && !has_flag(&rest, &["-l", "--list"]) {
                Builder::new(Write, "Creates a git tag.").because("changes repository refs")
            } else {
                Builder::new(Read, "Lists git tags.")
            }
        }
        "remote" => match first_positional(&rest) {
            None => Builder::new(Read, "Lists git remotes."),
            Some("update") => Builder::new(Network, "Fetches from git remotes.")
                .because("contacts remote servers"),
            Some(_) => Builder::new(Write, "Changes git remote configuration.")
                .because("edits .git/config"),
        },
        "config" => {
            if has_flag(
                &rest,
                &["--get", "--get-all", "--list", "-l", "--get-regexp"],
            ) || positional_count(&rest) <= 1
            {
                Builder::new(Read, "Reads git configuration.")
            } else {
                Builder::new(Write, "Changes git configuration.").because("edits git config files")
            }
        }
        "stash" => match first_positional(&rest) {
            Some("list") | Some("show") => Builder::new(Read, "Shows stashed changes."),
            Some("drop") | Some("clear") => Builder::new(Destructive, "Deletes stashed changes.")
                .because("dropped stashes are hard to recover"),
            _ => Builder::new(
                Write,
                "Saves or re-applies uncommitted changes (git stash).",
            )
            .because("changes the working tree"),
        },
        "reset" => {
            if has_flag(&rest, &["--hard", "--merge", "--keep"]) {
                Builder::new(
                    Destructive,
                    "Resets the branch and discards uncommitted changes.",
                )
                .because("--hard throws away working-tree changes")
            } else {
                Builder::new(
                    Write,
                    "Moves the branch pointer or unstages changes (git reset).",
                )
                .because("changes repository state")
            }
        }
        "clean"
            if has_flag(&rest, &["-n", "--dry-run"]) && !has_flag(&rest, &["-f", "--force"]) =>
        {
            Builder::new(
                Read,
                "Lists the untracked files git clean would delete, without deleting them.",
            )
            .because("--dry-run only")
        }
        "clean" => Builder::new(
            Destructive,
            "Deletes untracked files from the working tree.",
        )
        .because("untracked files are removed permanently"),
        "restore" => {
            if has_flag(&rest, &["--staged", "-S"]) && !has_flag(&rest, &["--worktree", "-W"]) {
                Builder::new(Write, "Unstages changes (git restore --staged).")
                    .because("changes the index")
            } else {
                Builder::new(
                    Destructive,
                    "Discards uncommitted changes in the listed files.",
                )
                .because("overwritten changes cannot be recovered")
            }
        }
        "checkout" => {
            if rest.iter().any(|a| a == "--" || a == ".") || has_flag(&rest, &["-f", "--force"]) {
                Builder::new(
                    Destructive,
                    "Overwrites files with versions from git, discarding changes.",
                )
                .because("local changes in those files are lost")
            } else {
                Builder::new(Write, "Switches branches or restores files (git checkout).")
                    .because("changes the working tree")
            }
        }
        "rm" => Builder::new(Destructive, "Deletes files and removes them from git.")
            .because("deletes files"),
        "push" => {
            let mut b = Builder::new(Network, "Uploads commits to a remote repository.")
                .because("sends data to a remote server");
            if has_flag(
                &rest,
                &[
                    "--force",
                    "-f",
                    "--force-with-lease",
                    "--mirror",
                    "--delete",
                    "-d",
                ],
            ) || rest
                .iter()
                .any(|a| a.starts_with('+') || a.starts_with(':'))
            {
                b.raise(
                    Destructive,
                    "force-push or remote deletion can overwrite or delete remote history",
                );
            }
            b
        }
        "pull" | "fetch" | "clone" | "ls-remote" | "submodule" => Builder::new(
            Network,
            format!("Contacts a remote repository (git {sub})."),
        )
        .because("network access"),
        "gc" | "prune" | "filter-branch" | "filter-repo" => Builder::new(
            Destructive,
            format!("Rewrites or prunes repository data (git {sub})."),
        )
        .because("can permanently delete unreachable history"),
        _ => Builder::new(Write, format!("Changes the repository (git {sub})."))
            .because("modifies files or repository state"),
    }
}

fn package_manager(pm: &str, sub: &str, args: &[String]) -> Builder {
    use Risk::*;
    match sub {
        "ls" | "list" | "view" | "info" | "why" | "explain" | "help" | "config" | "root"
        | "bin" | "prefix" => {
            Builder::new(Read, format!("Shows package information ({pm} {sub})."))
        }
        "" if pm == "yarn" || pm == "bun" => {
            Builder::new(Network, format!("Installs dependencies ({pm})."))
                .because("downloads packages")
        }
        "" => Builder::new(Read, format!("Prints {pm} usage.")),
        "install" | "i" | "ci" | "add" | "update" | "up" | "upgrade" | "outdated" | "audit"
        | "dlx" | "create" | "init" | "exec" | "x" | "fetch" | "dedupe" | "login" | "logout" => {
            Builder::new(
                Network,
                format!("{pm} {sub} contacts the package registry."),
            )
            .because("downloads packages and can run their install scripts")
        }
        "publish" | "unpublish" | "deprecate" | "dist-tag" | "owner" | "access" => {
            let mut b = Builder::new(
                Network,
                format!("Publishes or changes a package on the registry ({pm} {sub})."),
            )
            .because("uploads to a public registry");
            if sub == "unpublish" {
                b.raise(Destructive, "removes a published package");
            }
            b
        }
        "uninstall" | "remove" | "rm" | "un" | "prune" => {
            Builder::new(Write, format!("Removes dependencies ({pm} {sub})."))
                .because("edits package files and deletes from node_modules")
        }
        "run" | "run-script" | "test" | "t" | "start" | "build" | "dev" | "lint" | "stop"
        | "restart" => {
            let script = if matches!(sub, "run" | "run-script") {
                args.iter()
                    .skip_while(|a| a.as_str() != sub)
                    .nth(1)
                    .cloned()
                    .unwrap_or_default()
            } else {
                sub.to_string()
            };
            Builder::new(
                Write,
                format!("Runs the `{script}` script from package.json."),
            )
            .because("package scripts can run any command, including ones that change files")
        }
        // `yarn <script>` / `pnpm <script>` / `bun <script>`
        other => Builder::new(
            Write,
            format!("Runs `{pm} {other}`, likely a package.json script."),
        )
        .because("package scripts can run any command"),
    }
}

fn cargo(sub: &str, args: &[String]) -> Builder {
    use Risk::*;
    let _ = args;
    match sub {
        "metadata" | "tree" | "locate-project" | "pkgid" | "verify-project" | "help"
        | "version" | "read-manifest" => {
            Builder::new(Read, format!("Shows project information (cargo {sub})."))
        }
        "build" | "b" | "check" | "c" | "test" | "t" | "run" | "r" | "clippy" | "fmt" | "doc"
        | "d" | "bench" | "fix" => Builder::new(
            Write,
            format!("Builds or runs the Rust project (cargo {sub})."),
        )
        .because("writes to target/ and can execute project code and build scripts"),
        "fetch" | "install" | "update" | "add" | "search" | "publish" | "login" | "vendor"
        | "yank" | "owner" => Builder::new(
            Network,
            format!("cargo {sub} contacts crates.io or other registries."),
        )
        .because("network access"),
        "clean" => Builder::new(Destructive, "Deletes the target/ build directory.")
            .because("removes build output"),
        "new" | "init" | "remove" | "rm" => {
            Builder::new(Write, format!("Changes the project (cargo {sub})."))
                .because("creates or edits Cargo files")
        }
        _ => Builder::new(Write, format!("Runs `cargo {sub}`."))
            .because("cargo subcommands can build and execute code"),
    }
}

fn pip(tool: &str, sub: &str) -> Builder {
    use Risk::*;
    match sub {
        "list" | "show" | "freeze" | "check" | "help" | "" => Builder::new(
            Read,
            format!("Shows installed Python packages ({tool} {sub})."),
        ),
        "uninstall" => Builder::new(Destructive, "Uninstalls Python packages.")
            .because("removes installed packages"),
        _ => Builder::new(
            Network,
            format!("{tool} {sub} installs or changes Python packages."),
        )
        .because("downloads packages"),
    }
}

/// Arguments (and `--flag=value` values) that look like filesystem paths.
fn path_candidates(cmd: &ParsedCommand) -> Vec<&str> {
    let mut out = Vec::new();
    let looks_like_path = |s: &str| {
        !s.contains("://")
            && (s.contains('/')
                || s.contains('\\')
                || s.starts_with('~')
                || s == ".."
                || Path::new(s).is_absolute()
                || has_drive_prefix(s))
    };
    if looks_like_path(&cmd.program) {
        out.push(cmd.program.as_str());
    }
    for arg in &cmd.args {
        let value = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with('-') => value,
            _ if arg.starts_with('-') => continue,
            _ => arg.as_str(),
        };
        if looks_like_path(value) {
            out.push(value);
        }
    }
    out
}

fn has_drive_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// Returns a reason if `value` resolves outside `root` (lexically or via symlinks).
fn escapes_workspace(value: &str, cwd: &Path, root: &Path) -> Option<String> {
    let outside = || Some(format!("`{value}` points outside the workspace"));
    if value.starts_with('~') {
        return outside();
    }
    if has_drive_prefix(value) && !Path::new(value).is_absolute() {
        // "C:foo" is relative to another drive's current directory.
        return outside();
    }
    let joined = cwd.join(value);
    let Some(normalized) = normalize(&joined) else {
        return outside();
    };
    if !starts_with_ci(&normalized, root) {
        return outside();
    }
    // Existing paths: resolve symlinks and check again.
    if let Ok(real) = dunce::canonicalize(&normalized) {
        if !starts_with_ci(&real, root) {
            return Some(format!(
                "`{value}` is a link that points outside the workspace"
            ));
        }
    }
    None
}

/// Lexically resolves `.` and `..`; `None` if `..` climbs above the filesystem root.
fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

fn starts_with_ci(path: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        let p = path.to_string_lossy().to_lowercase().replace('/', "\\");
        let r = root.to_string_lossy().to_lowercase().replace('/', "\\");
        p == r || p.starts_with(&format!("{}\\", r.trim_end_matches('\\')))
    } else {
        path.starts_with(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::parse::parse;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    fn risk_of(line: &str) -> Risk {
        let (_d, root) = setup();
        classify(&parse(line).unwrap(), &root, &root).risk
    }

    #[test]
    fn read_only_commands() {
        for line in [
            "git status",
            "git log --oneline -5",
            "git diff HEAD~1",
            "git branch",
            "git branch -a",
            "git tag",
            "git remote -v",
            "git config --get user.name",
            "git stash list",
            "ls src",
            "cat README.md",
            "rg TODO src",
            "npm ls",
            "cargo metadata",
            "pip list",
            "node --version",
            "cargo --version",
            "find . -name '*.rs'",
            "jq .name package.json",
            "git",
            "git clean -n",
        ] {
            assert_eq!(risk_of(line), Risk::Read, "{line}");
        }
    }

    #[test]
    fn write_commands() {
        for line in [
            "git add .",
            "git commit -m msg",
            "git switch main",
            "git branch feature",
            "git stash",
            "git reset HEAD file",
            "git restore --staged a.txt",
            "npm run build",
            "npm test",
            "pnpm dev",
            "yarn lint",
            "cargo build",
            "cargo test",
            "node script.js",
            "python main.py",
            "mkdir out",
            "mv a.txt b.txt",
            "cp a b",
            "tsc -p .",
            "some-unknown-tool --flag",
            "sed -i s/a/b/ file.txt",
        ] {
            assert_eq!(risk_of(line), Risk::Write, "{line}");
        }
    }

    #[test]
    fn network_commands() {
        for line in [
            "git push",
            "git pull",
            "git fetch origin",
            "git clone https://github.com/a/b",
            "npm install",
            "npm i lodash",
            "pnpm add zod",
            "yarn",
            "cargo add serde",
            "cargo install ripgrep",
            "pip install requests",
            "python -m pip install x",
            "curl https://example.com",
            "npx create-vite",
            "gh pr list",
            "npm publish",
        ] {
            assert_eq!(risk_of(line), Risk::Network, "{line}");
        }
    }

    #[test]
    fn destructive_commands() {
        for line in [
            "rm file.txt",
            "rm -rf build",
            "git reset --hard",
            "git clean -fd",
            "git restore a.txt",
            "git checkout -- a.txt",
            "git checkout .",
            "git branch -D old",
            "git push --force",
            "git push origin :branch",
            "git stash drop",
            "git rm a.txt",
            "cargo clean",
            "find . -delete",
            "pip uninstall x",
            "npm unpublish pkg",
            "docker system prune",
        ] {
            assert_eq!(risk_of(line), Risk::Destructive, "{line}");
        }
    }

    #[test]
    fn blocked_commands() {
        for line in [
            "cmd /c dir",
            "powershell -Command Get-ChildItem",
            "pwsh",
            "bash -c ls",
            "sh script.sh",
            "C:\\Windows\\System32\\cmd.exe /c echo",
            "sudo rm x",
            "runas /user:admin x",
            "env FOO=1 node a.js",
            "xargs rm",
            "find . -exec rm {} +",
            "format C:",
            "shutdown /s",
            "reg add HKCU\\x",
            "netsh wlan show",
        ] {
            assert_eq!(risk_of(line), Risk::Blocked, "{line}");
        }
    }

    #[test]
    fn version_probe_is_read_but_not_for_blocked_programs() {
        assert_eq!(risk_of("rm --version"), Risk::Read);
        assert_eq!(risk_of("bash --version"), Risk::Blocked);
    }

    #[test]
    fn paths_outside_workspace_are_blocked() {
        for line in [
            "cat ../secret.txt",
            "cat src/../../secret.txt",
            "rm -rf ..",
            "ls ~",
            "cat ~/.ssh/id_rsa",
            "cp src/a.txt /tmp/a.txt",
            "git --git-dir=../other/.git status",
            "ls C:\\Windows",
            "type C:foo",
        ] {
            assert_eq!(risk_of(line), Risk::Blocked, "{line}");
        }
    }

    #[test]
    fn paths_inside_workspace_are_fine() {
        assert_eq!(risk_of("cat src/../README.md"), Risk::Read);
        assert_eq!(risk_of("ls src/nested"), Risk::Read);
        assert_eq!(risk_of("npm i @types/node"), Risk::Network);
        assert_eq!(risk_of("git log origin/main"), Risk::Read);
        assert_eq!(
            risk_of("git clone https://github.com/a/b.git"),
            Risk::Network
        );
    }

    #[test]
    fn absolute_path_inside_workspace_is_fine() {
        let (_d, root) = setup();
        let inside = root.join("src").join("nested");
        let line = format!("ls \"{}\"", inside.display());
        assert_eq!(
            classify(&parse(&line).unwrap(), &root, &root).risk,
            Risk::Read
        );
    }

    #[test]
    fn cwd_in_subfolder_still_bounded_by_root() {
        let (_d, root) = setup();
        let cwd = root.join("src");
        assert_eq!(
            classify(&parse("cat ../README.md").unwrap(), &cwd, &root).risk,
            Risk::Read
        );
        assert_eq!(
            classify(&parse("cat ../../x").unwrap(), &cwd, &root).risk,
            Risk::Blocked
        );
    }

    #[test]
    fn symlink_escape_is_blocked() {
        let (dir, root) = setup();
        let outside = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.path(), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(outside.path(), &link).is_ok();
        if !made {
            eprintln!("symlinks unavailable; skipping");
            return;
        }
        assert_eq!(
            classify(&parse("ls ./link").unwrap(), &root, &root).risk,
            Risk::Blocked
        );
    }

    #[test]
    fn the_deciding_reason_comes_first() {
        let (_d, root) = setup();
        let c = classify(&parse("type ..\\secret.txt").unwrap(), &root, &root);
        assert_eq!(c.risk, Risk::Blocked);
        assert!(
            c.reasons[0].contains("outside the workspace"),
            "{:?}",
            c.reasons
        );
    }

    #[test]
    fn explains_itself() {
        let (_d, root) = setup();
        let c = classify(&parse("rm -rf build").unwrap(), &root, &root);
        assert!(c.summary.contains("`build`"));
        assert!(c.reasons.iter().any(|r| r.contains("recursive")));
        assert!(c.reasons.iter().any(|r| r.contains("forced")));
    }

    #[test]
    fn program_stem_strips_paths_and_extensions() {
        assert_eq!(program_stem("C:\\Program Files\\nodejs\\npm.cmd"), "npm");
        assert_eq!(program_stem("./node_modules/.bin/vite"), "vite");
        assert_eq!(program_stem("Git.EXE"), "git");
    }
}
