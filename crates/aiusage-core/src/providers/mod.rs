pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod kiro;
pub mod opencode;

use crate::discover;
use crate::locks;
use crate::model::{ProviderId, SnapshotDTO, Trouble};
use crate::redact;
use crate::runner::{self, Output, Request};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct QueryOptions {
    pub manual: bool,
    pub unlock: bool,
    pub timeout: Option<Duration>,
    pub custom_paths: BTreeMap<ProviderId, PathBuf>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub claude_status_line_file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Parsed<T> {
    Ok(T),
    ModelSuspected,
    Failed(Trouble),
}

fn lock_trouble() -> Trouble {
    Trouble::transient(
        "the answer did not look like the built-in usage report; automatic refresh is paused until you retry this tool",
    )
}

pub fn query(provider: ProviderId, opts: &QueryOptions) -> SnapshotDTO {
    query_at(provider, locate(provider, opts), opts)
}

pub fn query_all(opts: &QueryOptions) -> Vec<SnapshotDTO> {
    thread::scope(|scope| {
        let pending: Vec<_> = ProviderId::ALL
            .into_iter()
            .map(|provider| match locate(provider, opts) {
                Some(path) => Err((
                    provider,
                    scope.spawn(move || query_at(provider, Some(path), opts)),
                )),
                None => Ok(query_at(provider, None, opts)),
            })
            .collect();
        pending
            .into_iter()
            .map(|p| match p {
                Ok(snap) => snap,
                Err((provider, handle)) => handle
                    .join()
                    .unwrap_or_else(|_| SnapshotDTO::failed(provider, true, internal_error())),
            })
            .collect()
    })
}

fn locate(provider: ProviderId, opts: &QueryOptions) -> Option<PathBuf> {
    catch_unwind(|| {
        discover::find(
            provider,
            opts.custom_paths.get(&provider).map(PathBuf::as_path),
        )
    })
    .unwrap_or(None)
}

fn internal_error() -> Trouble {
    Trouble::transient("internal error while reading usage")
}

fn query_at(provider: ProviderId, path: Option<PathBuf>, opts: &QueryOptions) -> SnapshotDTO {
    let installed = path.is_some();
    catch_unwind(AssertUnwindSafe(|| {
        if let Some(program) = path.as_deref() {
            let locked = locks::with(|book| {
                if opts.unlock {
                    book.release(provider);
                }
                book.check(provider, program)
            });
            if locked {
                let mut snap = SnapshotDTO::failed(provider, installed, lock_trouble());
                snap.locked = true;
                return snap;
            }
        }
        let ctx = Ctx {
            provider,
            path: path.as_deref(),
            opts,
            now: now_ms(),
        };
        let mut snap = match provider {
            ProviderId::Claude => claude::read(&ctx),
            ProviderId::Codex => codex::read(&ctx),
            ProviderId::Antigravity => antigravity::read(&ctx),
            ProviderId::Kiro => kiro::read(&ctx),
            ProviderId::Opencode => opencode::read(&ctx),
        };
        snap.locked = path.is_some() && locks::is_locked(provider);
        snap
    }))
    .unwrap_or_else(|_| SnapshotDTO::failed(provider, installed, internal_error()))
}

pub(crate) struct Ctx<'a> {
    pub provider: ProviderId,
    pub path: Option<&'a Path>,
    pub opts: &'a QueryOptions,
    pub now: i64,
}

impl Ctx<'_> {
    pub fn request(&self, program: &Path, args: &[&str], timeout: Duration) -> Request {
        let mut req = Request::new(
            program,
            args.iter().copied(),
            self.opts.timeout.unwrap_or(timeout),
        );
        req.env = discover::child_env();
        req.cancel = self.opts.cancel.clone();
        req
    }

    pub fn run(&self, req: &Request) -> Result<Output, Trouble> {
        runner::run(req).map_err(spawn_trouble)
    }

    pub fn engage_lock(&self) -> Trouble {
        if let Some(program) = self.path {
            locks::with(|book| book.engage(self.provider, program));
        }
        lock_trouble()
    }
}

pub(crate) fn spawn_trouble(err: std::io::Error) -> Trouble {
    if err.kind() == std::io::ErrorKind::NotFound {
        Trouble::setup("the CLI was not found")
    } else {
        Trouble::transient(format!(
            "the CLI could not start: {}",
            redact::summarize(&err.to_string())
        ))
    }
}

pub(crate) fn not_installed(provider: ProviderId, name: &str) -> SnapshotDTO {
    SnapshotDTO::failed(provider, false, Trouble::setup(format!("{name} not found")))
}

pub(crate) fn run_failure(what: &str, out: &Output) -> Trouble {
    if out.timed_out {
        return Trouble::transient(format!("{what} timed out"));
    }
    if out.cancelled {
        return Trouble::transient(format!("{what} was cancelled"));
    }
    let detail = redact::summarize(&out.stderr);
    match (detail.is_empty(), out.code) {
        (false, _) => Trouble::transient(format!("{what}: {detail}")),
        (true, Some(code)) => Trouble::transient(format!("{what} exited with code {code}")),
        (true, None) => Trouble::transient(format!("{what} ended without an answer")),
    }
}

pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

pub(crate) fn parse_iso_ms(text: &str) -> Option<i64> {
    text.trim()
        .parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
        .filter(|&ms| ms > 0)
}

pub(crate) fn contains_any(text: &str, needles: &[&str]) -> bool {
    let lower = text.to_lowercase();
    needles.iter().any(|n| lower.contains(n))
}

pub(crate) fn spend(value: &serde_json::Value) -> (f64, f64) {
    let turns = value
        .get("num_turns")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let tokens = value
        .get("usage")
        .and_then(serde_json::Value::as_object)
        .map(|usage| {
            usage
                .iter()
                .filter(|(k, _)| k.ends_with("_tokens"))
                .filter_map(|(_, v)| v.as_f64())
                .sum::<f64>()
        })
        .unwrap_or(0.0);
    (turns, tokens)
}
