use crate::model::ProviderId;
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub fn find(provider: ProviderId, custom: Option<&Path>) -> Option<PathBuf> {
    candidates(provider, custom)
        .into_iter()
        .find(|p| is_program(p))
}

pub fn candidates(provider: ProviderId, custom: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = custom.map(Path::to_path_buf).into_iter().collect();
    if provider == ProviderId::Antigravity
        && let Some(p) = env::var_os("ANTIGRAVITY_CLI_PATH").filter(|p| !p.is_empty())
    {
        out.push(PathBuf::from(p));
    }
    out.extend(known_paths(provider));
    let name = program_name(provider);
    for dir in env::split_paths(&search_path()) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        out.push(dir.join(name));
        if let Some(rel) = npm_program(provider) {
            out.push(dir.join("node_modules").join(rel));
        }
    }
    out
}

pub fn child_env() -> Vec<(OsString, OsString)> {
    if cfg!(windows) {
        Vec::new()
    } else {
        vec![("PATH".into(), search_path().clone())]
    }
}

fn program_name(provider: ProviderId) -> &'static str {
    match (provider, cfg!(windows)) {
        (ProviderId::Claude, true) => "claude.exe",
        (ProviderId::Claude, false) => "claude",
        (ProviderId::Codex, true) => "codex.exe",
        (ProviderId::Codex, false) => "codex",
        (ProviderId::Antigravity, true) => "agy.exe",
        (ProviderId::Antigravity, false) => "agy",
        (ProviderId::Kiro, true) => "kiro-cli.exe",
        (ProviderId::Kiro, false) => "kiro-cli",
        (ProviderId::Opencode, true) => "opencode.exe",
        (ProviderId::Opencode, false) => "opencode",
    }
}

fn npm_program(provider: ProviderId) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let (pkg, triple) = if cfg!(target_arch = "aarch64") {
        ("codex-win32-arm64", "aarch64-pc-windows-msvc")
    } else {
        ("codex-win32-x64", "x86_64-pc-windows-msvc")
    };
    match provider {
        ProviderId::Codex => Some(
            [
                "@openai",
                "codex",
                "node_modules",
                "@openai",
                pkg,
                "vendor",
                triple,
                "bin",
                "codex.exe",
            ]
            .iter()
            .collect(),
        ),
        ProviderId::Opencode => Some(["@opencode", "cli", "bin", "opencode.exe"].iter().collect()),
        _ => None,
    }
}

pub(crate) fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

#[cfg(windows)]
fn known_paths(provider: ProviderId) -> Vec<PathBuf> {
    let home = home();
    let local = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join("AppData").join("Local")));
    let roaming = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join("AppData").join("Roaming")));
    let npm = |rel: Option<PathBuf>| {
        roaming
            .as_ref()
            .zip(rel)
            .map(|(r, rel)| r.join("npm").join("node_modules").join(rel))
    };
    let paths = match provider {
        ProviderId::Claude => vec![home.map(|h| h.join(".local").join("bin").join("claude.exe"))],
        ProviderId::Codex => vec![
            local.map(|l| {
                l.join("Programs")
                    .join("OpenAI")
                    .join("Codex")
                    .join("bin")
                    .join("codex.exe")
            }),
            npm(npm_program(provider)),
        ],
        ProviderId::Antigravity => vec![local.map(|l| l.join("agy").join("bin").join("agy.exe"))],
        ProviderId::Kiro => vec![local.map(|l| l.join("Kiro-Cli").join("kiro-cli.exe"))],
        ProviderId::Opencode => vec![
            home.map(|h| h.join(".opencode").join("bin").join("opencode.exe")),
            npm(npm_program(provider)),
        ],
    };
    paths.into_iter().flatten().collect()
}

#[cfg(not(windows))]
fn known_paths(provider: ProviderId) -> Vec<PathBuf> {
    let name = program_name(provider);
    let mut out = Vec::new();
    if let Some(h) = home() {
        if provider == ProviderId::Opencode {
            out.push(h.join(".opencode").join("bin").join(name));
        }
        out.push(h.join(".local").join("bin").join(name));
    }
    out.push(Path::new("/opt/homebrew/bin").join(name));
    out.push(Path::new("/usr/local/bin").join(name));
    out
}

#[cfg(windows)]
pub fn is_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && path.is_file()
}

#[cfg(not(windows))]
pub fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn search_path() -> &'static OsString {
    static PATH: OnceLock<OsString> = OnceLock::new();
    PATH.get_or_init(|| {
        let current = env::var_os("PATH").unwrap_or_default();
        if cfg!(windows) {
            return current;
        }
        let mut dirs: Vec<PathBuf> = Vec::new();
        let extra: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin"]
            .iter()
            .map(PathBuf::from)
            .chain(home().into_iter().flat_map(|h| {
                [
                    h.join(".local").join("bin"),
                    h.join(".opencode").join("bin"),
                ]
            }))
            .collect();
        let shell = shell_path().unwrap_or_default();
        for dir in env::split_paths(&shell)
            .chain(env::split_paths(&current))
            .chain(extra)
        {
            if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        env::join_paths(dirs).unwrap_or(current)
    })
}

#[cfg(target_os = "macos")]
fn shell_path() -> Option<OsString> {
    use crate::runner::{Request, run};
    use std::time::Duration;
    let shell = env::var_os("SHELL")
        .filter(|s| Path::new(s).is_absolute())
        .unwrap_or_else(|| "/bin/zsh".into());
    let out = run(&Request::new(
        shell,
        ["-l", "-c", "env -0"],
        Duration::from_secs(3),
    ))
    .ok()?;
    if out.timed_out {
        return None;
    }
    parse_env_path(&out.stdout)
}

#[cfg(not(target_os = "macos"))]
fn shell_path() -> Option<OsString> {
    None
}

pub fn parse_env_path(env0: &str) -> Option<OsString> {
    env0.split('\0')
        .enumerate()
        .map(|(i, entry)| match i {
            0 => entry.rsplit('\n').next().unwrap_or(entry),
            _ => entry,
        })
        .find_map(|entry| entry.strip_prefix("PATH="))
        .filter(|p| !p.is_empty())
        .map(OsString::from)
}
