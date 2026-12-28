use aiusage_core::{ProviderId, QueryOptions, query};
use serde_json::json;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

fn main() -> ExitCode {
    let mut opts = QueryOptions::default();
    let mut only: Vec<ProviderId> = ProviderId::ALL.to_vec();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--timeout-ms" => match args.next().and_then(|v| v.parse().ok()) {
                Some(ms) => opts.timeout = Some(Duration::from_millis(ms)),
                None => return usage("--timeout-ms needs a number"),
            },
            "--only" => {
                let list = args.next().unwrap_or_default();
                let parsed: Option<Vec<ProviderId>> =
                    list.split(',').map(ProviderId::parse).collect();
                match parsed {
                    Some(p) if !p.is_empty() => only = p,
                    _ => return usage("--only needs a list such as claude,codex"),
                }
            }
            "--manual" => opts.manual = true,
            "--unlock" => opts.unlock = true,
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = only
            .iter()
            .map(|&p| {
                let opts = &opts;
                scope.spawn(move || {
                    let start = Instant::now();
                    let snap = query(p, opts);
                    (p, start.elapsed(), snap)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let report: Vec<_> = results
        .into_iter()
        .map(|(p, elapsed, snap)| {
            json!({
                "provider": p,
                "elapsedMs": elapsed.as_millis() as u64,
                "tightest": snap.tightest().map(|(kind, w)| json!({"kind": kind, "usedPercent": w.used_percent})),
                "snapshot": snap,
            })
        })
        .collect();
    match serde_json::to_string_pretty(&report) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn usage(problem: &str) -> ExitCode {
    eprintln!(
        "{problem}\nusage: probe [--timeout-ms N] [--only claude,codex] [--manual] [--unlock]"
    );
    ExitCode::from(2)
}
