//! Which shell an interactive terminal runs, and with what environment. Rust decides this; the
//! WebView can't name a program, arguments or a folder (ADR-0010).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A program to start in the PTY.
#[derive(Debug, Clone)]
pub struct ShellSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Short label for the tab ("pwsh", "bash").
    pub label: String,
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn label_of(program: &Path) -> String {
    program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "shell".into())
}

/// The user's shell: PowerShell 7 if installed, else Windows PowerShell, else `cmd.exe` on
/// Windows; `$SHELL` (if it is an absolute path to a file), else bash or sh elsewhere.
pub fn default_shell() -> Option<ShellSpec> {
    #[cfg(windows)]
    {
        let system_root = std::env::var_os("SystemRoot").map(PathBuf::from);
        let candidates = [
            on_path("pwsh.exe"),
            system_root
                .as_ref()
                .map(|r| r.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")),
            on_path("powershell.exe"),
            system_root.as_ref().map(|r| r.join(r"System32\cmd.exe")),
        ];
        let program = candidates.into_iter().flatten().find(|p| p.is_file())?;
        let is_powershell = label_of(&program)
            .to_ascii_lowercase()
            .contains("powershell")
            || label_of(&program).eq_ignore_ascii_case("pwsh");
        let args = if is_powershell {
            vec!["-NoLogo".into()]
        } else {
            Vec::new()
        };
        Some(ShellSpec {
            label: label_of(&program),
            program,
            args,
        })
    }
    #[cfg(not(windows))]
    {
        let from_env = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_file());
        let program = from_env
            .or_else(|| Some(PathBuf::from("/bin/bash")).filter(|p| p.is_file()))
            .or_else(|| Some(PathBuf::from("/bin/sh")).filter(|p| p.is_file()))?;
        Some(ShellSpec {
            label: label_of(&program),
            program,
            args: vec!["-l".into()],
        })
    }
}

/// Variables Relay sets for every terminal; everything else is inherited from Relay's own
/// environment, which never holds provider keys (those only reach the agent engine's process).
pub fn extra_env() -> Vec<(OsString, OsString)> {
    vec![
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "Relay".into()),
    ]
}

/// Environment variables that must not leak into terminals even if Relay was started with
/// them: OpenCode's own configuration points at Relay's private engine directories.
pub fn is_blocked_env(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("OPENCODE_") || upper == "RELAY_ENGINE_PASSWORD"
}

/// Lets programs in Relay's terminals receive Ctrl+C. Windows passes "ignore Ctrl+C" on to
/// child processes, and Relay may have inherited it from whatever started it (a launcher, an IDE
/// task); a shell started with it set would ignore Ctrl+C for every program it runs. This only
/// clears the flag for Relay's own process, once, before the first terminal starts.
pub fn allow_ctrl_c_for_children() {
    #[cfg(windows)]
    {
        static DONE: OnceLock<()> = OnceLock::new();
        DONE.get_or_init(|| {
            #[link(name = "kernel32")]
            extern "system" {
                fn SetConsoleCtrlHandler(
                    handler: Option<unsafe extern "system" fn(u32) -> i32>,
                    add: i32,
                ) -> i32;
            }
            // SAFETY: a null handler with add = FALSE only resets the process's "ignore
            // Ctrl+C" attribute; it registers nothing and touches no memory.
            unsafe {
                SetConsoleCtrlHandler(None, 0);
            }
        });
    }
}

/// Whether Relay (and therefore any shell it starts) runs with administrator/root rights.
/// Checked once; the terminal says so in its tab instead of starting elevated silently.
pub fn is_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // High (S-1-16-12288) or System (S-1-16-16384) mandatory level means elevated.
            std::process::Command::new("whoami")
                .arg("/groups")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map(|o| {
                    let text = String::from_utf8_lossy(&o.stdout);
                    text.contains("S-1-16-12288") || text.contains("S-1-16-16384")
                })
                .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            std::process::Command::new("id")
                .arg("-u")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
                .unwrap_or(false)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_shell() {
        let shell = default_shell().expect("a shell exists on the test machine");
        assert!(shell.program.is_absolute(), "{:?}", shell.program);
        assert!(shell.program.is_file());
        assert!(!shell.label.is_empty());
    }

    #[test]
    fn engine_settings_are_blocked() {
        assert!(is_blocked_env("OPENCODE_CONFIG_DIR"));
        assert!(is_blocked_env("opencode_server_password"));
        assert!(!is_blocked_env("PATH"));
    }
}
