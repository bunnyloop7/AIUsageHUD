use aiusage_core::alerts::ALERTS_FILE;
use aiusage_core::cache::{CACHE_FILE, Cache};
use aiusage_core::runner::{self, OUTPUT_LIMIT, Request, Step};
use aiusage_core::store::Store;
use aiusage_core::{
    AlertKind, Alerts, Outcome, ProviderId, QueryOptions, SnapshotDTO, Status, TroubleSeverity,
    UsageWindow, WindowKind, is_locked, mark_resets, merge_snapshot, query,
};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

const HELPER: &str = "AIUSAGE_TEST_HELPER";
const FAKE_FILE: &str = "AIUSAGE_FAKE_FILE";
const FAKE_LOG: &str = "AIUSAGE_FAKE_LOG";
const FAKE_NO_V2: &str = "AIUSAGE_FAKE_NO_V2";

fn main() {
    if let Ok(mode) = env::var(HELPER) {
        helper(&mode);
        return;
    }
    let tests: &[(&str, fn())] = &[
        (
            "large stdout and stderr together do not deadlock",
            large_output,
        ),
        ("output beyond the limit is cut but drained", output_limit),
        ("timeout ends the grandchild too", timeout_kills_tree),
        (
            "a grandchild holding the pipe after the child exits",
            child_exits_first,
        ),
        (
            "interactive mode answers lines and closes stdin",
            interactive,
        ),
        ("cancel stops the run", cancel),
        (
            "a missing program is reported as not found",
            missing_program,
        ),
        (
            "kiro safety lock and explicit retry without --v2",
            kiro_lock,
        ),
        ("claude model reply engages the safety lock", claude_lock),
        (
            "claude statusLine cache answers without starting the CLI",
            claude_status_line,
        ),
        (
            "claude statusLine cache never rolls a reading back or drops a limit",
            claude_status_line_order,
        ),
        (
            "a rejected claude statusLine cache falls back to the shared cache first",
            claude_status_line_shared_fallback,
        ),
        ("codex app-server conversation", codex_app_server),
        (
            "a codex answer is preferred over any session log",
            codex_live_over_logs,
        ),
        (
            "a failed codex query skips future log entries and keeps newer values",
            codex_failure_uses_logs,
        ),
        (
            "a future codex time cached by an older version is dropped and rewritten",
            codex_future_cache,
        ),
        (
            "opencode stopped service asks for a manual check",
            opencode_service_stopped,
        ),
        (
            "a fresh shared cache answers all five tools without a CLI run",
            shared_cache_hit,
        ),
        (
            "the shared cache falls back to the CLI when it may not be used",
            shared_cache_fallback,
        ),
        (
            "an expired reset from codex is not a recovery",
            codex_expired_reset,
        ),
        (
            "an expired reset from claude is not a recovery",
            claude_expired_reset,
        ),
        (
            "an expired reset from the claude statusLine cache is not a recovery",
            status_line_expired_reset,
        ),
        (
            "an expired reset from opencode is not a recovery",
            opencode_expired_reset,
        ),
        (
            "an expired reset from antigravity is not a recovery",
            antigravity_expired_reset,
        ),
        (
            "an expired reset from kiro is neither a limit nor a recovery",
            kiro_expired_reset,
        ),
    ];
    let mut failed = 0;
    for (name, test) in tests {
        let start = Instant::now();
        let result = std::panic::catch_unwind(test);
        let status = if result.is_ok() { "ok" } else { "FAILED" };
        if result.is_err() {
            failed += 1;
        }
        println!(
            "test {name} ... {status} ({} ms)",
            start.elapsed().as_millis()
        );
    }
    println!(
        "\ntest result: {}. {} passed; {failed} failed",
        if failed == 0 { "ok" } else { "FAILED" },
        tests.len() - failed
    );
    if failed > 0 {
        process::exit(1);
    }
}

#[allow(clippy::zombie_processes)]
fn helper(mode: &str) {
    let mut out = std::io::stdout().lock();
    match mode {
        "flood" => {
            let chunk = vec![b'o'; 16 * 1024];
            let err_chunk = vec![b'e'; 16 * 1024];
            let mut err = std::io::stderr().lock();
            for _ in 0..64 {
                out.write_all(&chunk).unwrap();
                err.write_all(&err_chunk).unwrap();
            }
        }
        "huge" => {
            let chunk = vec![b'x'; 64 * 1024];
            for _ in 0..80 {
                out.write_all(&chunk).unwrap();
            }
        }
        "sleep" => thread::sleep(Duration::from_secs(30)),
        "spawn-then-sleep" | "spawn-then-exit" => {
            let child = process::Command::new(env::current_exe().unwrap())
                .env(HELPER, "sleep")
                .spawn()
                .unwrap();
            writeln!(out, "{}", child.id()).unwrap();
            out.flush().unwrap();
            if mode == "spawn-then-sleep" {
                thread::sleep(Duration::from_secs(30));
            }
        }
        "echo" => {
            for line in std::io::stdin().lock().lines() {
                writeln!(out, "got:{}", line.unwrap()).unwrap();
                out.flush().unwrap();
            }
        }
        "fake-cli" => fake_cli(&mut out),
        "fake-codex" => {
            let answers = fs::read_to_string(env::var(FAKE_FILE).unwrap()).unwrap();
            let lines: Vec<&str> = answers.lines().collect();
            for line in std::io::stdin().lock().lines() {
                let line = line.unwrap();
                if line.contains("\"initialize\"") {
                    writeln!(out, "{}\n{}", lines[0], lines[1]).unwrap();
                } else if line.contains("account/rateLimits/read") {
                    writeln!(out, "{}", lines[2]).unwrap();
                }
                out.flush().unwrap();
            }
        }
        _ => process::exit(99),
    }
}

fn fake_cli(out: &mut impl Write) {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Ok(log) = env::var(FAKE_LOG) {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .unwrap();
        writeln!(f, "{}", args.join(" ")).unwrap();
    }
    if args.first().map(String::as_str) == Some("whoami") {
        writeln!(out, "Logged in with Builder ID").unwrap();
        return;
    }
    if args.first().map(String::as_str) == Some("--version") {
        writeln!(out, "opencode v2.6.4").unwrap();
        return;
    }
    if args.join(" ") == "service status" {
        writeln!(out, "stopped").unwrap();
        return;
    }
    if env::var(FAKE_NO_V2).is_ok() && args.iter().any(|a| a == "--v2") {
        eprintln!("error: unexpected argument '--v2' found");
        process::exit(2);
    }
    let mut answer = String::new();
    fs::File::open(env::var(FAKE_FILE).unwrap())
        .unwrap()
        .read_to_string(&mut answer)
        .unwrap();
    write!(out, "{answer}").unwrap();
}

fn helper_request(mode: &str, timeout: Duration) -> Request {
    Request::new(env::current_exe().unwrap(), Vec::<String>::new(), timeout).env(HELPER, mode)
}

fn large_output() {
    let start = Instant::now();
    let out = runner::run(&helper_request("flood", Duration::from_secs(20))).unwrap();
    assert!(out.success(), "{out:?}");
    assert_eq!(out.stdout.len(), 1024 * 1024);
    assert_eq!(out.stderr.len(), 1024 * 1024);
    assert!(!out.stdout_truncated && !out.stderr_truncated);
    assert!(start.elapsed() < Duration::from_secs(10));
}

fn output_limit() {
    let out = runner::run(&helper_request("huge", Duration::from_secs(20))).unwrap();
    assert!(out.success());
    assert_eq!(out.stdout.len(), OUTPUT_LIMIT);
    assert!(out.stdout_truncated);
}

fn grandchild(out: &str) -> u32 {
    out.lines()
        .next()
        .and_then(|l| l.trim().parse().ok())
        .expect("grandchild pid")
}

fn timeout_kills_tree() {
    let start = Instant::now();
    let out = runner::run(&helper_request(
        "spawn-then-sleep",
        Duration::from_millis(1500),
    ))
    .unwrap();
    assert!(out.timed_out);
    assert!(
        start.elapsed() < Duration::from_secs(8),
        "{:?}",
        start.elapsed()
    );
    assert_gone(grandchild(&out.stdout));
}

fn child_exits_first() {
    let start = Instant::now();
    let out = runner::run(&helper_request("spawn-then-exit", Duration::from_secs(20))).unwrap();
    assert!(!out.timed_out);
    assert_eq!(out.code, Some(0));
    assert!(
        start.elapsed() < Duration::from_secs(6),
        "{:?}",
        start.elapsed()
    );
    assert_gone(grandchild(&out.stdout));
}

fn interactive() {
    let mut seen = Vec::new();
    let start = Instant::now();
    let out = runner::run_interactive(
        &helper_request("echo", Duration::from_secs(20)),
        &["hello".to_string()],
        &mut |line| {
            seen.push(line.to_string());
            match line {
                "got:hello" => Step::Send(vec!["again".into()]),
                "got:again" => Step::Finish,
                _ => Step::Continue,
            }
        },
    )
    .unwrap();
    assert_eq!(seen, ["got:hello", "got:again"]);
    assert!(!out.timed_out);
    assert_eq!(out.code, Some(0));
    assert!(start.elapsed() < Duration::from_secs(5));
}

fn cancel() {
    let flag = Arc::new(AtomicBool::new(false));
    let mut req = helper_request("sleep", Duration::from_secs(20));
    req.cancel = Some(flag.clone());
    let setter = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        flag.store(true, Ordering::SeqCst);
    });
    let start = Instant::now();
    let out = runner::run(&req).unwrap();
    setter.join().unwrap();
    assert!(out.cancelled && !out.timed_out);
    assert!(start.elapsed() < Duration::from_secs(6));
}

fn missing_program() {
    let dir = scratch("missing");
    let req = Request::new(dir.join("nothing.exe"), ["x"], Duration::from_secs(1));
    let err = runner::run(&req).unwrap_err();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("aiusage-test-{}-{name}", process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn fake_options(provider: ProviderId, manual: bool) -> QueryOptions {
    let mut opts = QueryOptions {
        manual,
        ..Default::default()
    };
    opts.custom_paths
        .insert(provider, env::current_exe().unwrap());
    opts
}

fn retry_options(provider: ProviderId) -> QueryOptions {
    let mut opts = QueryOptions {
        manual: true,
        unlock: true,
        ..Default::default()
    };
    opts.custom_paths
        .insert(provider, env::current_exe().unwrap());
    opts
}

struct FakeEnv {
    dir: PathBuf,
    log: PathBuf,
    answer: PathBuf,
}

impl FakeEnv {
    fn new(name: &str, mode: &str) -> FakeEnv {
        let dir = scratch(name);
        let fake = FakeEnv {
            log: dir.join("calls.log"),
            answer: dir.join("answer.txt"),
            dir,
        };
        unsafe {
            env::set_var(HELPER, mode);
            env::set_var(FAKE_FILE, &fake.answer);
            env::set_var(FAKE_LOG, &fake.log);
            env::set_var("CODEX_HOME", fake.dir.join("codex-home"));
        }
        fake
    }

    fn answer(&self, text: &str) {
        fs::write(&self.answer, text).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }
}

impl Drop for FakeEnv {
    fn drop(&mut self) {
        unsafe {
            for key in [HELPER, FAKE_FILE, FAKE_LOG, FAKE_NO_V2, "CODEX_HOME"] {
                env::remove_var(key);
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn kiro_lock() {
    let fake = FakeEnv::new("kiro", "fake-cli");
    fake.answer("I can help with that! Your usage looks fine.");
    let snap = query(ProviderId::Kiro, &fake_options(ProviderId::Kiro, false));
    assert_eq!(snap.status, Status::Error);
    assert_eq!(snap.trouble_severity, Some(TroubleSeverity::Transient));
    assert!(snap.locked);
    assert!(is_locked(ProviderId::Kiro));
    assert_eq!(
        fake.calls(),
        ["whoami", "chat --no-interactive --v2 /usage"]
    );

    let again = query(ProviderId::Kiro, &fake_options(ProviderId::Kiro, false));
    assert_eq!(again.status, Status::Error);
    assert!(again.locked);
    let manual = query(ProviderId::Kiro, &fake_options(ProviderId::Kiro, true));
    assert!(manual.locked);
    assert_eq!(fake.calls().len(), 2, "no run while locked");

    fake.answer(&fs::read_to_string(fixture("kiro_usage.txt")).unwrap());
    unsafe { env::set_var(FAKE_NO_V2, "1") };
    let retried = query(ProviderId::Kiro, &retry_options(ProviderId::Kiro));
    assert_eq!(retried.status, Status::Ok, "{retried:?}");
    assert!(!retried.locked);
    assert!(!is_locked(ProviderId::Kiro));
    let monthly = retried.monthly.unwrap();
    assert!((monthly.used_percent - 29.89).abs() < 1e-9);
    assert_eq!(
        &fake.calls()[2..],
        [
            "whoami",
            "chat --no-interactive --v2 /usage",
            "chat --no-interactive /usage"
        ]
    );
}

fn claude_lock() {
    let fake = FakeEnv::new("claude", "fake-cli");
    fake.answer(
        "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}}\n\
         {\"type\":\"result\",\"subtype\":\"success\",\"num_turns\":1,\"result\":\"ok\",\"usage\":{\"input_tokens\":12,\"output_tokens\":3}}\n",
    );
    let snap = query(ProviderId::Claude, &fake_options(ProviderId::Claude, false));
    assert_eq!(snap.status, Status::Error);
    assert!(is_locked(ProviderId::Claude));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0],
        "-p /usage --output-format stream-json --verbose --model haiku --effort low --tools  --strict-mcp-config --setting-sources project --no-session-persistence"
    );

    assert_eq!(
        query(ProviderId::Claude, &fake_options(ProviderId::Claude, false)).status,
        Status::Error
    );
    assert!(query(ProviderId::Claude, &fake_options(ProviderId::Claude, true)).locked);
    assert_eq!(fake.calls().len(), 1);

    fake.answer(&fs::read_to_string(fixture("claude_usage_stream.jsonl")).unwrap());
    let retried = query(ProviderId::Claude, &retry_options(ProviderId::Claude));
    assert_eq!(retried.status, Status::Ok, "{retried:?}");
    assert!(!is_locked(ProviderId::Claude));
    assert!(retried.five_hour.is_some() && retried.seven_day.is_some());
}

fn claude_status_line() {
    let fake = FakeEnv::new("claude", "fake-cli");
    fake.answer(&fs::read_to_string(fixture("claude_usage_stream.jsonl")).unwrap());
    let file = fake.dir.join("claude-statusline.json");
    let now = jiff::Timestamp::now().as_millisecond();
    let s = now / 1000;
    let cache = format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":12,"resets_at":{}}},"seven_day":{{"used_percentage":34,"resets_at":{}}}}}}}"#,
        s + 3600,
        now + 86_400_000
    );
    fs::write(&file, &cache).unwrap();
    let with_file = |manual: bool| {
        let mut opts = fake_options(ProviderId::Claude, manual);
        opts.claude_status_line_file = Some(file.clone());
        opts
    };
    let snap = query(ProviderId::Claude, &with_file(false));
    assert_eq!(snap.status, Status::Ok, "{snap:?}");
    assert!(snap.installed && !snap.stale && !snap.locked);
    assert_eq!(
        snap.five_hour
            .as_ref()
            .map(|w| (w.used_percent, w.resets_at)),
        Some((12.0, Some((s + 3600) * 1000)))
    );
    assert_eq!(snap.seven_day.as_ref().map(|w| w.used_percent), Some(34.0));
    assert!(fake.calls().is_empty());

    let missing_cli = {
        let mut opts = with_file(false);
        opts.custom_paths
            .insert(ProviderId::Claude, fake.dir.join("no-such-claude"));
        opts
    };
    let alone = query(ProviderId::Claude, &missing_cli);
    assert_eq!(alone.status, Status::Ok, "{alone:?}");
    assert_eq!(
        alone.installed,
        aiusage_core::discover::find(ProviderId::Claude, Some(&fake.dir.join("no-such-claude")))
            .is_some()
    );
    assert!(fake.calls().is_empty());

    let manual = query(ProviderId::Claude, &with_file(true));
    assert_eq!(manual.status, Status::Ok, "{manual:?}");
    assert_eq!(fake.calls().len(), 1);

    let mut seen = 1;
    let stale = jiff::Timestamp::from_millisecond(now - 6 * 60_000).unwrap();
    for (text, aged) in [
        (cache.as_str(), true),
        ("{ broken", false),
        (r#"{"rate_limits":{}}"#, false),
        (
            &*format!(
                r#"{{"rate_limits":{{"five_hour":{{"used_percentage":12,"resets_at":{}}}}}}}"#,
                s - 5
            ),
            false,
        ),
    ] {
        fs::write(&file, text).unwrap();
        if aged {
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(
                    std::time::SystemTime::UNIX_EPOCH
                        + Duration::from_millis(stale.as_millisecond() as u64),
                )
                .unwrap();
        }
        let back = query(ProviderId::Claude, &with_file(false));
        seen += 1;
        assert_eq!(back.status, Status::Ok, "{text} {back:?}");
        assert!(!back.locked && !is_locked(ProviderId::Claude));
        assert_eq!(fake.calls().len(), seen, "{text}");
    }
    fs::remove_file(&file).unwrap();
    let gone = query(ProviderId::Claude, &with_file(false));
    assert_eq!(gone.status, Status::Ok);
    assert_eq!(fake.calls().len(), seen + 1);
    let off = query(ProviderId::Claude, &fake_options(ProviderId::Claude, false));
    assert_eq!(off.status, Status::Ok);
    assert_eq!(fake.calls().len(), seen + 2);
    assert!(!is_locked(ProviderId::Claude));
}

fn status_line_text(at: i64, five: Option<(u8, i64)>, seven: Option<(u8, i64)>) -> String {
    let limits: Vec<String> = [("five_hour", five), ("seven_day", seven)]
        .into_iter()
        .filter_map(|(key, w)| {
            w.map(|(used, reset)| {
                format!(r#""{key}":{{"used_percentage":{used},"resets_at":{reset}}}"#)
            })
        })
        .collect();
    format!(
        r#"{{"observedAt":{at},"rate_limits":{{{}}}}}"#,
        limits.join(",")
    )
}

fn claude_status_line_order() {
    let fake = FakeEnv::new("statusline-order", "fake-cli");
    fake.answer(&fs::read_to_string(fixture("claude_usage_stream.jsonl")).unwrap());
    let file = fake.dir.join("claude-statusline.json");
    let now = now_ms();
    let at = now - MINUTE;
    let ahead = second_floor(now + 60 * MINUTE);
    let past = second_floor(now - MINUTE);
    let five = Some((12, ahead));
    let seven = Some((34, ahead));
    let mut previous = SnapshotDTO::ok(ProviderId::Claude, at);
    previous.five_hour = Some(UsageWindow::new(12.0, Some(ahead)));
    previous.seven_day = Some(UsageWindow::new(34.0, Some(ahead)));
    let runs = |text: &str, previous: Option<&SnapshotDTO>| {
        fs::write(&file, text).unwrap();
        let mut opts = fake_options(ProviderId::Claude, false);
        opts.claude_status_line_file = Some(file.clone());
        opts.previous = previous.cloned();
        let before = fake.calls().len();
        let snap = query(ProviderId::Claude, &opts);
        assert_eq!(snap.status, Status::Ok, "{text} {snap:?}");
        (fake.calls().len() - before, snap)
    };
    let applied = |label: &str, text: &str, previous: Option<&SnapshotDTO>| {
        let (ran, snap) = runs(text, previous);
        assert_eq!(ran, 0, "{label}");
        snap
    };
    let rejected = |label: &str, text: &str, previous: &SnapshotDTO| {
        assert_eq!(runs(text, Some(previous)).0, 1, "{label}");
    };

    let same = status_line_text(at, five, seven);
    let snap = applied("same time and values", &same, Some(&previous));
    assert_eq!(snap.observed_at, Some(at));
    assert_eq!(snap.five_hour, previous.five_hour);
    assert_eq!(snap.seven_day, previous.seven_day);

    let newer = status_line_text(at + 1, Some((13, ahead)), seven);
    let snap = applied("newer", &newer, Some(&previous));
    assert_eq!(snap.observed_at, Some(at + 1));
    assert_eq!(snap.five_hour.unwrap().used_percent, 13.0);

    let mut scoped = previous.clone();
    scoped.model_weekly = Some(UsageWindow::new(50.0, Some(ahead)));
    scoped.extra_usage = Some(UsageWindow::new(1.0, None));
    applied("unsupported limits alone", &newer, Some(&scoped));

    rejected("older", &status_line_text(at - 1, five, seven), &previous);
    rejected(
        "five hour missing",
        &status_line_text(at + 1, None, seven),
        &previous,
    );
    rejected(
        "seven day missing",
        &status_line_text(at + 1, five, None),
        &previous,
    );
    rejected(
        "five hour expired",
        &status_line_text(at + 1, Some((12, past)), seven),
        &previous,
    );
    rejected(
        "seven day expired",
        &status_line_text(at + 1, five, Some((34, past))),
        &previous,
    );
    let mut later = previous.clone();
    later.observed_at = Some(now + 10 * MINUTE);
    rejected(
        "previous reading ahead of the clock",
        &status_line_text(now, five, seven),
        &later,
    );

    applied(
        "first partial reading",
        &status_line_text(at, five, None),
        None,
    );
    let mut partial = previous.clone();
    partial.seven_day = None;
    applied(
        "partial stays partial",
        &status_line_text(at + 1, five, None),
        Some(&partial),
    );
    let failed = SnapshotDTO::empty(ProviderId::Claude, Status::Error, true);
    applied(
        "no earlier usage",
        &status_line_text(at, None, seven),
        Some(&failed),
    );

    let expired = status_line_text(at, Some((71, past)), seven);
    let first = applied("first reading with an expired limit", &expired, None);
    assert_blank(&first.five_hour);
    applied("the same expired limit again", &expired, Some(&first));
    let mut lapsed = previous.clone();
    lapsed.five_hour = Some(UsageWindow::new(12.0, Some(past)));
    applied(
        "a limit that has since reset may be left out",
        &status_line_text(at + 1, None, seven),
        Some(&lapsed),
    );

    let untimed = format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":12,"resets_at":{ahead}}},"seven_day":{{"used_percentage":34,"resets_at":{ahead}}}}}}}"#
    );
    fs::write(&file, &untimed).unwrap();
    let stamped = applied("file time", &untimed, None);
    applied("unchanged file", &untimed, Some(&stamped));
    let mut after = stamped.clone();
    after.observed_at = stamped.observed_at.map(|t| t + MINUTE);
    rejected("file older than the last reading", &untimed, &after);
}

fn claude_status_line_shared_fallback() {
    let home = FakeHome::new("statusline-shared");
    home.fake
        .answer(&fs::read_to_string(fixture("claude_usage_stream.jsonl")).unwrap());
    let at = second_floor(now_ms() - MINUTE);
    home.write(ProviderId::Claude, at);
    let file = home.fake.dir.join("claude-statusline.json");
    let ahead = second_floor(now_ms() + 60 * MINUTE);
    fs::write(
        &file,
        status_line_text(at - 2 * MINUTE, Some((77, ahead)), None),
    )
    .unwrap();
    let mut previous = SnapshotDTO::ok(ProviderId::Claude, at - MINUTE);
    previous.five_hour = Some(UsageWindow::new(10.0, Some(ahead)));
    let mut opts = home.options(false);
    opts.claude_status_line_file = Some(file);
    opts.previous = Some(previous);
    let (ran, snap) = home.runs(ProviderId::Claude, &opts);
    assert!(!ran, "{:?}", home.fake.calls());
    assert_eq!(snap.observed_at, Some(at));
    assert_eq!(snap.five_hour.unwrap().used_percent, 12.0);

    opts.shared_cache_dir = None;
    assert!(home.runs(ProviderId::Claude, &opts).0);
}

const ACCOUNT_VARS: &[&str] = &[
    "CLAUDE_CONFIG_DIR",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CODEX_HOME",
    "ANTIGRAVITY_CLI_PATH",
    "KIRO_HOME",
    "KIRO_API_KEY",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "OPENCODE_CONFIG_DIR",
];
const HOME_VARS: &[&str] = &["HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA"];

struct FakeHome {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    cache: PathBuf,
    fake: FakeEnv,
}

impl FakeHome {
    fn new(name: &str) -> FakeHome {
        let fake = FakeEnv::new(name, "fake-cli");
        let saved = ACCOUNT_VARS
            .iter()
            .chain(HOME_VARS)
            .map(|&k| (k, env::var_os(k)))
            .collect();
        let home = fake.dir.join("home");
        unsafe {
            for key in ACCOUNT_VARS {
                env::remove_var(key);
            }
            for key in HOME_VARS {
                env::set_var(key, &home);
            }
        }
        #[cfg(unix)]
        let programs = ["claude", "codex", "agy", "kiro-cli", "opencode"]
            .map(|n| home.join(".local/bin").join(n))
            .to_vec();
        #[cfg(windows)]
        let programs = [
            ".local/bin/claude.exe",
            "Programs/OpenAI/Codex/bin/codex.exe",
            "agy/bin/agy.exe",
            "Kiro-Cli/kiro-cli.exe",
            ".opencode/bin/opencode.exe",
        ]
        .map(|n| home.join(n))
        .to_vec();
        for program in &programs {
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(env::current_exe().unwrap(), program).unwrap();
            #[cfg(windows)]
            fs::copy(env::current_exe().unwrap(), program).unwrap();
        }
        #[cfg(unix)]
        {
            let opencode = home.join(".opencode/bin/opencode");
            fs::create_dir_all(opencode.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(env::current_exe().unwrap(), opencode).unwrap();
        }
        for p in ProviderId::ALL {
            let found = aiusage_core::discover::find(p, None).unwrap();
            assert!(
                found.starts_with(&home),
                "{p:?} would run a real CLI: {found:?}"
            );
        }
        let cache = fake.dir.join("shared");
        fs::create_dir_all(&cache).unwrap();
        fake.answer(&fs::read_to_string(fixture("kiro_usage.txt")).unwrap());
        FakeHome { saved, cache, fake }
    }

    fn write(&self, provider: ProviderId, at: i64) {
        let reset = at + 86_400_000;
        let secs = reset / 1000;
        let window = format!(r#"{{"usedPercent":12,"resetsAt":{reset}}}"#);
        let (name, body) = match provider {
            ProviderId::Claude => (
                "claude-rate-limits.json",
                format!(
                    r#"{{"observed_at":{},"five_hour":{{"used_percentage":12,"resets_at":{secs}}}}}"#,
                    at / 1000
                ),
            ),
            ProviderId::Codex => (
                "codex-limits.json",
                format!(r#"{{"at":{at},"value":{{"fiveHour":{window}}}}}"#),
            ),
            ProviderId::Opencode => (
                "opencode-limits.json",
                format!(r#"{{"at":{at},"value":{{"fiveHour":{window}}}}}"#),
            ),
            ProviderId::Kiro => (
                "kiro-credits.json",
                format!(r#"{{"at":{at},"value":{{"used":1,"total":8}}}}"#),
            ),
            ProviderId::Antigravity => (
                "antigravity-groups.json",
                format!(
                    r#"{{"at":{at},"value":[{{"name":"One","buckets":[{{"window":"5h","remaining_fraction":0.5}}]}}]}}"#
                ),
            ),
        };
        fs::write(self.cache.join(name), body).unwrap();
    }

    fn options(&self, manual: bool) -> QueryOptions {
        QueryOptions {
            manual,
            shared_cache_dir: Some(self.cache.clone()),
            ..Default::default()
        }
    }

    fn runs(&self, provider: ProviderId, opts: &QueryOptions) -> (bool, SnapshotDTO) {
        let before = self.fake.calls().len();
        let snap = query(provider, opts);
        (self.fake.calls().len() > before, snap)
    }
}

impl Drop for FakeHome {
    fn drop(&mut self) {
        unsafe {
            for (key, value) in &self.saved {
                match value {
                    Some(v) => env::set_var(key, v),
                    None => env::remove_var(key),
                }
            }
        }
    }
}

fn second_floor(ms: i64) -> i64 {
    ms / 1000 * 1000
}

fn shared_cache_hit() {
    let home = FakeHome::new("shared-hit");
    let at = second_floor(now_ms() - MINUTE);
    for p in ProviderId::ALL {
        home.write(p, at);
        let (ran, snap) = home.runs(p, &home.options(false));
        assert!(!ran, "{p:?} {:?}", home.fake.calls());
        assert_eq!(snap.status, Status::Ok, "{snap:?}");
        assert_eq!(snap.observed_at, Some(at));
        assert!(snap.installed && !snap.stale);

        let mut older = home.options(false);
        older.previous = Some(SnapshotDTO {
            observed_at: Some(at - 1),
            ..snap.clone()
        });
        assert!(!home.runs(p, &older).0, "{p:?} newer than the last answer");
    }
}

fn shared_cache_fallback() {
    let home = FakeHome::new("shared-fallback");
    let at = second_floor(now_ms() - MINUTE);
    for p in ProviderId::ALL {
        home.write(p, at);
        let mut off = home.options(false);
        off.shared_cache_dir = None;
        assert!(home.runs(p, &off).0, "{p:?} off");
        assert!(home.runs(p, &home.options(true)).0, "{p:?} manual");

        let mut custom = home.options(false);
        custom.custom_paths.insert(p, env::current_exe().unwrap());
        assert!(home.runs(p, &custom).0, "{p:?} custom path");

        let cached = aiusage_core::shared_cache::load(p, &home.cache, now_ms()).unwrap();
        let mut same = home.options(false);
        same.previous = Some(cached.clone());
        assert!(home.runs(p, &same).0, "{p:?} not newer");

        let mut wider = cached.clone();
        wider.observed_at = Some(at - MINUTE);
        wider.extra_usage = Some(UsageWindow::new(1.0, None));
        let mut missing = home.options(false);
        missing.previous = Some(wider);
        assert!(home.runs(p, &missing).0, "{p:?} fewer limits");

        home.write(p, at - 10 * MINUTE);
        assert!(home.runs(p, &home.options(false)).0, "{p:?} stale");
    }
    fs::write(
        home.cache.join("kiro-credits.json"),
        format!(r#"{{"at":{at},"value":{{"used":1,"total":1e25}}}}"#),
    )
    .unwrap();
    assert!(
        home.runs(ProviderId::Kiro, &home.options(false)).0,
        "unfit credits"
    );
    for (p, key) in [
        (ProviderId::Claude, "CLAUDE_CONFIG_DIR"),
        (ProviderId::Codex, "CODEX_HOME"),
        (ProviderId::Kiro, "KIRO_HOME"),
        (ProviderId::Opencode, "XDG_DATA_HOME"),
    ] {
        home.write(p, at);
        unsafe { env::set_var(key, home.fake.dir.join("other")) };
        assert!(home.runs(p, &home.options(false)).0, "{p:?} {key}");
        unsafe { env::remove_var(key) };
    }

    let line = home.fake.dir.join("claude-statusline.json");
    let reset = now_ms() / 1000 + 3600;
    fs::write(
        &line,
        format!(
            r#"{{"rate_limits":{{"five_hour":{{"used_percentage":77,"resets_at":{reset}}}}}}}"#
        ),
    )
    .unwrap();
    home.write(ProviderId::Claude, at);
    let mut preferred = home.options(false);
    preferred.claude_status_line_file = Some(line);
    let (ran, snap) = home.runs(ProviderId::Claude, &preferred);
    assert!(!ran);
    assert_eq!(snap.five_hour.unwrap().used_percent, 77.0);

    home.fake.answer("I can help with that!");
    let (ran, locked) = home.runs(ProviderId::Kiro, &home.options(true));
    assert!(ran && locked.locked, "{locked:?}");
    home.write(ProviderId::Kiro, at);
    let (ran, snap) = home.runs(ProviderId::Kiro, &home.options(false));
    assert!(!ran && snap.locked && snap.monthly.is_none(), "{snap:?}");
    home.fake
        .answer(&fs::read_to_string(fixture("kiro_usage.txt")).unwrap());
    let (ran, snap) = home.runs(ProviderId::Kiro, &home.options(true));
    assert!(!ran && snap.locked, "a refresh keeps the lock: {snap:?}");
    assert!(!query(ProviderId::Kiro, &retry_options(ProviderId::Kiro)).locked);
}

fn codex_app_server() {
    let fake = FakeEnv::new("codex", "fake-codex");
    fake.answer(&fs::read_to_string(fixture("codex_app_server.jsonl")).unwrap());
    let snap = query(ProviderId::Codex, &fake_options(ProviderId::Codex, false));
    let now = jiff::Timestamp::now().as_millisecond();
    assert_eq!(snap.status, Status::Ok, "{snap:?}");
    assert!(snap.installed && !snap.stale);
    assert_eq!(
        snap.five_hour,
        Some(UsageWindow::new(71.0, Some(1_798_470_883_000)).normalized(now))
    );
    assert_eq!(
        snap.seven_day,
        Some(UsageWindow::new(41.0, Some(1_799_021_576_000)).normalized(now))
    );
}

fn codex_log(fake: &FakeEnv, entries: &[(i64, u8)]) {
    let day = fake.dir.join("codex-home/sessions/2027/01/15");
    fs::create_dir_all(&day).unwrap();
    let lines: String = entries
        .iter()
        .map(|&(at, pct)| {
            format!(
                "{{\"timestamp\":\"{}\",\"payload\":{{\"rate_limits\":{{\"primary\":{{\"used_percent\":{pct},\"window_minutes\":300}}}}}}}}\n",
                iso(at)
            )
        })
        .collect();
    fs::write(day.join("rollout-a.jsonl"), lines).unwrap();
}

fn codex_query() -> SnapshotDTO {
    query(ProviderId::Codex, &fake_options(ProviderId::Codex, false))
}

fn five_percent(snap: &SnapshotDTO) -> Option<f64> {
    snap.five_hour.as_ref().map(|w| w.used_percent)
}

fn codex_live_over_logs() {
    let fake = FakeEnv::new("codex-live", "fake-codex");
    let reset = now_ms() / 1000 + 3600;
    fake.answer(&format!(
        "{{\"id\":1,\"result\":{{}}}}\n{{\"method\":\"skills/changed\"}}\n{{\"id\":2,\"result\":{{\"rateLimits\":{{\"primary\":{{\"usedPercent\":71,\"windowDurationMins\":300,\"resetsAt\":{reset}}}}}}}}}\n"
    ));
    for at in [now_ms() + 60 * MINUTE, now_ms() - MINUTE] {
        codex_log(&fake, &[(at, 5)]);
        let snap = codex_query();
        assert_eq!(five_percent(&snap), Some(71.0), "{snap:?}");
        assert!(snap.observed_at.unwrap() <= now_ms(), "{snap:?}");
        assert!(!snap.stale && snap.trouble.is_none(), "{snap:?}");
    }
}

fn codex_failure_uses_logs() {
    let fake = FakeEnv::new("codex-failed", "fake-codex");
    fake.answer(
        "{\"id\":1,\"result\":{}}\n{\"method\":\"skills/changed\"}\n{\"id\":2,\"error\":{\"message\":\"upstream unavailable\"}}\n",
    );
    let now = now_ms();
    let success = |at: i64| {
        let mut snap = SnapshotDTO::ok(ProviderId::Codex, at);
        snap.five_hour = Some(UsageWindow::new(80.0, Some(now + 60 * MINUTE)));
        snap
    };
    let logged = now - 30 * MINUTE;
    codex_log(&fake, &[(logged, 20), (now + 60 * MINUTE, 99)]);

    let failed = codex_query();
    assert_eq!(five_percent(&failed), Some(20.0), "{failed:?}");
    assert_eq!(failed.observed_at, Some(logged));
    assert!(failed.stale && failed.installed);
    assert_eq!(failed.trouble_severity, Some(TroubleSeverity::Transient));
    assert_eq!(Outcome::of(&failed), Outcome::Transient);

    for at in [now - MINUTE, logged] {
        let merged = merge_snapshot(Some(&success(at)), failed.clone(), now);
        assert_eq!(five_percent(&merged), Some(80.0), "{merged:?}");
        assert_eq!(merged.observed_at, Some(at));
        assert!(merged.stale);
        assert_eq!(merged.trouble, failed.trouble);
        assert_eq!(merged.trouble_severity, Some(TroubleSeverity::Transient));
    }
    let merged = merge_snapshot(Some(&success(logged - 1)), failed.clone(), now);
    assert_eq!(merged, failed);
}

fn codex_future_cache() {
    let fake = FakeEnv::new("codex-future-cache", "fake-codex");
    let store = Store::new(fake.dir.join("data"));
    let now = now_ms();
    let reset = now / 1000 + 3600;
    let ahead = now + 60 * MINUTE;
    store
        .write(
            CACHE_FILE,
            format!(
                r#"{{"version":1,"snapshots":[{{"provider":"codex","status":"ok","installed":true,"fiveHour":{{"usedPercent":71.0,"resetsAt":{}}},"stale":false,"observedAt":{ahead}}}]}}"#,
                reset * 1000
            )
            .as_bytes(),
        )
        .unwrap();
    let mut cache = Cache::load(&store);
    assert!(cache.restored(now_ms()).is_empty());

    fake.answer(
        "{\"id\":1,\"result\":{}}\n{\"method\":\"skills/changed\"}\n{\"id\":2,\"error\":{\"message\":\"upstream unavailable\"}}\n",
    );
    codex_log(&fake, &[(now - 30 * MINUTE, 20), (ahead, 99)]);
    let failed = codex_query();
    let shown = merge_snapshot(cache.get(ProviderId::Codex), failed.clone(), now_ms());
    assert_eq!(shown, failed);
    assert_eq!(five_percent(&shown), Some(20.0));
    assert_eq!(shown.trouble_severity, Some(TroubleSeverity::Transient));

    fake.answer(&format!(
        "{{\"id\":1,\"result\":{{}}}}\n{{\"method\":\"skills/changed\"}}\n{{\"id\":2,\"result\":{{\"rateLimits\":{{\"primary\":{{\"usedPercent\":71,\"windowDurationMins\":300,\"resetsAt\":{reset}}}}}}}}}\n"
    ));
    let mut fresh = codex_query();
    mark_resets(cache.get(ProviderId::Codex), &mut fresh, now_ms());
    let live = merge_snapshot(Some(&shown), fresh.clone(), now_ms());
    assert_eq!(live, fresh);
    assert!(cache.record(&live), "{live:?}");
    cache.save(&store).unwrap();
    let restored = Cache::load(&store).restored(now_ms());
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].observed_at, live.observed_at);
    assert_eq!(five_percent(&restored[0]), Some(71.0));

    store
        .write(
            ALERTS_FILE,
            format!(
                r#"{{"version":1,"episodes":[{{"provider":"codex","window":"fiveHour","high":true,"percent":95.0,"resetsAt":{},"at":{ahead},"unread":"limit"}}]}}"#,
                reset * 1000 + 4 * 60 * MINUTE
            )
            .as_bytes(),
        )
        .unwrap();
    let mut alerts = Alerts::load(&store);
    let observed = alerts.observe(&live, 90.0, now_ms());
    assert!(observed.events.is_empty(), "{observed:?}");
    assert!(observed.changed);
    alerts.save(&store).unwrap();
    assert_eq!(Alerts::load(&store).kind_of(ProviderId::Codex), None);
}

fn opencode_service_stopped() {
    let fake = FakeEnv::new("opencode", "fake-cli");
    fake.answer(&fs::read_to_string(fixture("opencode_limits.json")).unwrap());
    let snap = query(
        ProviderId::Opencode,
        &fake_options(ProviderId::Opencode, false),
    );
    assert_eq!(snap.status, Status::Setup, "{snap:?}");
    assert_eq!(
        snap.trouble.as_deref(),
        Some("the OpenCode background service is not running (refresh manually to check)")
    );
    assert_eq!(fake.calls(), ["--version", "service status"]);
    let manual = query(
        ProviderId::Opencode,
        &fake_options(ProviderId::Opencode, true),
    );
    assert_eq!(manual.status, Status::Ok, "{manual:?}");
    assert_eq!(
        &fake.calls()[2..],
        ["--version", "api experimental.usage.limits"]
    );
}

const MINUTE: i64 = 60_000;

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
}

fn recovered_after_full(snap: &SnapshotDTO) -> Vec<(String, WindowKind)> {
    assert_eq!(snap.status, Status::Ok, "{snap:?}");
    let now = now_ms();
    let earlier = now - 5 * MINUTE;
    let mut full = snap.clone();
    full.observed_at = Some(earlier);
    for w in full.windows_mut().filter(|w| w.is_some()) {
        *w = Some(UsageWindow::new(95.0, Some(now - MINUTE)));
    }
    let mut alerts = Alerts::default();
    alerts.observe(&full, 90.0, earlier);
    alerts
        .observe(snap, 90.0, now)
        .events
        .into_iter()
        .map(|a| {
            assert_eq!(a.kind, AlertKind::Recovered, "{a:?}");
            (a.group, a.window)
        })
        .collect()
}

fn top(kind: WindowKind) -> (String, WindowKind) {
    (String::new(), kind)
}

fn assert_blank(w: &Option<UsageWindow>) {
    assert_eq!(*w, Some(UsageWindow::new(0.0, None)));
}

fn codex_expired_reset() {
    let fake = FakeEnv::new("codex-expired", "fake-codex");
    let s = now_ms() / 1000;
    fake.answer(&format!(
        "{{\"id\":1,\"result\":{{}}}}\n{{\"method\":\"skills/changed\"}}\n{{\"id\":2,\"result\":{{\"rateLimits\":{{\"primary\":{{\"usedPercent\":71,\"windowDurationMins\":300,\"resetsAt\":{}}},\"secondary\":{{\"usedPercent\":3,\"windowDurationMins\":10080,\"resetsAt\":{}}}}}}}}}\n",
        s - 60,
        s + 86_400
    ));
    let snap = query(ProviderId::Codex, &fake_options(ProviderId::Codex, false));
    assert_blank(&snap.five_hour);
    assert_eq!(recovered_after_full(&snap), [top(WindowKind::SevenDay)]);
}

fn claude_expired_reset() {
    let fake = FakeEnv::new("claude-expired", "fake-cli");
    let now = now_ms();
    let (past, ahead) = (iso(now - MINUTE), iso(now + 1440 * MINUTE));
    fake.answer(&format!(
        "{{\"type\":\"system\",\"usage_report\":{{\"rate_limits\":{{\"limits\":[{{\"kind\":\"session\",\"percent\":71,\"resets_at\":\"{past}\"}},{{\"kind\":\"weekly_all\",\"percent\":3,\"resets_at\":\"{ahead}\"}},{{\"kind\":\"weekly_scoped\",\"percent\":71,\"resets_at\":\"{past}\"}}],\"extra_usage\":{{\"is_enabled\":true,\"utilization\":71,\"resets_at\":\"{past}\"}}}}}}}}\n"
    ));
    let snap = query(ProviderId::Claude, &fake_options(ProviderId::Claude, false));
    assert_blank(&snap.five_hour);
    assert_blank(&snap.model_weekly);
    assert_blank(&snap.extra_usage);
    assert_eq!(recovered_after_full(&snap), [top(WindowKind::SevenDay)]);
}

fn status_line_expired_reset() {
    let fake = FakeEnv::new("statusline-expired", "fake-cli");
    let file = fake.dir.join("claude-statusline.json");
    let s = now_ms() / 1000;
    fs::write(
        &file,
        format!(
            r#"{{"rate_limits":{{"five_hour":{{"used_percentage":71,"resets_at":{}}},"seven_day":{{"used_percentage":3,"resets_at":{}}}}}}}"#,
            s - 60,
            s + 86_400
        ),
    )
    .unwrap();
    let mut opts = fake_options(ProviderId::Claude, false);
    opts.claude_status_line_file = Some(file);
    let snap = query(ProviderId::Claude, &opts);
    assert!(fake.calls().is_empty());
    assert_blank(&snap.five_hour);
    assert_eq!(recovered_after_full(&snap), [top(WindowKind::SevenDay)]);
}

fn opencode_expired_reset() {
    let fake = FakeEnv::new("opencode-expired", "fake-cli");
    let now = now_ms();
    let (past, ahead) = (now - MINUTE, now + 1440 * MINUTE);
    fake.answer(&format!(
        r#"{{"data":{{"go":{{"rolling":{{"percent":71,"resetsAt":{past}}},"weekly":{{"percent":3,"resetsAt":{ahead}}},"monthly":{{"percent":71,"limited":true,"resetsAt":{past}}}}}}}}}"#
    ));
    let snap = query(
        ProviderId::Opencode,
        &fake_options(ProviderId::Opencode, true),
    );
    assert_blank(&snap.five_hour);
    assert_blank(&snap.monthly);
    assert_eq!(recovered_after_full(&snap), [top(WindowKind::SevenDay)]);
}

fn antigravity_expired_reset() {
    let fake = FakeEnv::new("antigravity-expired", "fake-cli");
    let now = now_ms();
    let (past, ahead) = (iso(now - MINUTE), iso(now + 1440 * MINUTE));
    fake.answer(&format!(
        r#"{{"status":"SUCCESS","command":{{"data":{{"groups":[{{"name":"A","buckets":[{{"window":"5h","remaining_fraction":0.29,"reset_time":"{past}"}},{{"window":"weekly","remaining_fraction":0.97,"reset_time":"{ahead}"}}]}},{{"name":"B","buckets":[{{"window":"5h","remaining_fraction":1.0}},{{"window":"weekly","remaining_fraction":0.29,"reset_time":"{past}"}}]}}]}}}}}}"#
    ));
    let snap = query(
        ProviderId::Antigravity,
        &fake_options(ProviderId::Antigravity, false),
    );
    assert_blank(&snap.slots[0].five_hour);
    assert_blank(&snap.slots[1].five_hour);
    assert_blank(&snap.slots[1].seven_day);
    assert_eq!(
        recovered_after_full(&snap),
        [
            ("A".to_string(), WindowKind::SevenDay),
            ("B".to_string(), WindowKind::FiveHour),
        ]
    );
}

fn kiro_expired_reset() {
    let fake = FakeEnv::new("kiro-expired", "fake-cli");
    let day = &iso(now_ms() - 1440 * MINUTE)[..10];
    for (used, percent) in [(9500, 95.0), (300, 3.0)] {
        fake.answer(&format!(
            "Estimated Usage | resets on {day} | KIRO POWER\nCredits ({used} of 10000 covered in plan)\n"
        ));
        let snap = query(ProviderId::Kiro, &fake_options(ProviderId::Kiro, false));
        assert_eq!(snap.status, Status::Ok, "{snap:?}");
        let monthly = snap.monthly.clone().unwrap();
        assert_eq!(
            (monthly.used_percent, monthly.resets_at),
            (percent, None),
            "the screen keeps the reported amount"
        );
        assert_eq!(
            Alerts::default().observe(&snap, 90.0, now_ms()).events,
            [],
            "{used}"
        );
        assert_eq!(recovered_after_full(&snap), [], "{used}");
    }
}

fn assert_gone(pid: u32) {
    let until = Instant::now() + Duration::from_secs(3);
    while alive(pid) {
        assert!(Instant::now() < until, "process {pid} is still running");
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let running = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        CloseHandle(handle);
        running
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}
