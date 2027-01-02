use crate::model::{ProviderId, SnapshotDTO, Status, TroubleSeverity};

pub const SECOND: i64 = 1_000;
pub const MINUTE: i64 = 60 * SECOND;
pub const SCAN_EVERY: i64 = 30 * SECOND;
const BUSY_INTERVAL: i64 = 3 * MINUTE;
const IDLE_INTERVAL: i64 = 20 * MINUTE;
const OPENCODE_INTERVAL: i64 = 10 * MINUTE;
const ACTIVE_WINDOW: i64 = 10 * MINUTE;
const SETTLE: i64 = 30 * SECOND;
const RESET_DELAY: i64 = 5 * SECOND;
const SELF_WRITE_GRACE: i64 = 5 * SECOND;
const QUIET_KEPT: usize = 4;
const WAKE_DELAY: i64 = 5 * SECOND;
const MANUAL_COOLDOWN: i64 = 10 * SECOND;
const BACKOFF_MINUTES: [i64; 5] = [1, 2, 4, 8, 15];
const JITTER: f64 = 0.1;
const CLOCK_SLIP: i64 = MINUTE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Transient,
    Problem,
    Locked,
}

impl Outcome {
    pub fn of(snap: &SnapshotDTO) -> Outcome {
        match (snap.locked, snap.status, snap.trouble_severity) {
            (true, _, _) => Outcome::Locked,
            (_, Status::Ok, Some(TroubleSeverity::Transient)) if snap.stale => Outcome::Transient,
            (_, Status::Ok, _) => Outcome::Ok,
            (_, _, Some(TroubleSeverity::Transient)) | (_, Status::Error, None) => {
                Outcome::Transient
            }
            _ => Outcome::Problem,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub provider: ProviderId,
    pub manual: bool,
    pub unlock: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub start: Vec<Start>,
    pub wake_at: Option<i64>,
}

#[derive(Clone, Debug, Default)]
struct Tool {
    enabled: bool,
    running: bool,
    soon: Option<i64>,
    manual: Option<bool>,
    queued: Option<bool>,
    refreshing: bool,
    last_manual: Option<i64>,
    started: Option<i64>,
    outcome: Option<Outcome>,
    retry_at: Option<i64>,
    failures: usize,
    activity: Option<i64>,
    active_since: Option<i64>,
    reset_at: Option<i64>,
    quiet: Vec<(i64, i64)>,
}

impl Tool {
    fn own_write(&self, at: i64) -> bool {
        (self.running && self.started.is_some_and(|s| at >= s))
            || self
                .quiet
                .iter()
                .any(|&(from, to)| (from..=to).contains(&at))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Poller {
    tools: [Tool; 5],
    suspended: bool,
    hold_until: Option<i64>,
    seen: Option<i64>,
}

fn earliest(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

impl Poller {
    pub fn new() -> Poller {
        Poller::default()
    }

    fn tool(&mut self, provider: ProviderId) -> &mut Tool {
        &mut self.tools[provider.index()]
    }

    fn tick(&mut self, now: i64) {
        if self.seen.is_some_and(|s| s - now > CLOCK_SLIP) {
            self.hold_until = None;
            for t in &mut self.tools {
                t.started = t.running.then_some(now);
                t.retry_at = None;
                t.last_manual = None;
                t.activity = None;
                t.active_since = None;
                t.reset_at = None;
                t.quiet.clear();
                t.soon = if t.enabled && !t.running && t.outcome != Some(Outcome::Locked) {
                    Some(now)
                } else {
                    t.soon.map(|s| s.min(now))
                };
            }
        }
        self.seen = Some(now);
    }

    pub fn is_running(&self, provider: ProviderId) -> bool {
        self.tools[provider.index()].running
    }

    pub fn set_enabled(&mut self, provider: ProviderId, on: bool, now: i64) {
        self.tick(now);
        let t = self.tool(provider);
        if on && !t.enabled {
            t.soon = Some(now);
        }
        if !on {
            t.soon = None;
            t.manual = None;
            t.queued = None;
            t.refreshing = false;
        }
        t.enabled = on;
    }

    pub fn activity(&mut self, provider: ProviderId, at: i64) {
        let t = self.tool(provider);
        if t.own_write(at) {
            return;
        }
        if t.started.is_none_or(|s| at > s) && t.active_since.is_none() {
            t.active_since = Some(at);
        }
        t.activity = t.activity.max(Some(at));
    }

    pub fn request(&mut self, provider: ProviderId, unlock: bool, now: i64) -> bool {
        self.tick(now);
        let t = self.tool(provider);
        if !t.enabled || t.last_manual.is_some_and(|m| now - m < MANUAL_COOLDOWN) {
            return false;
        }
        t.last_manual = Some(now);
        if t.running {
            t.queued = Some(unlock || t.queued == Some(true));
        } else {
            t.manual = Some(unlock || t.manual == Some(true));
            t.soon = earliest(t.soon, Some(now));
        }
        true
    }

    pub fn refresh(&mut self, provider: ProviderId, now: i64) -> bool {
        let accepted = self.request(provider, false, now);
        if accepted {
            self.tool(provider).refreshing = true;
        }
        accepted
    }

    pub fn pending(&self) -> Vec<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .filter(|p| self.tools[p.index()].refreshing)
            .collect()
    }

    pub fn nudge(&mut self, provider: ProviderId, now: i64) {
        self.tick(now);
        let t = self.tool(provider);
        if t.enabled {
            t.soon = earliest(t.soon, Some(now));
        }
    }

    pub fn lock_lifted(&mut self, provider: ProviderId, now: i64) {
        self.tick(now);
        let t = self.tool(provider);
        if t.outcome == Some(Outcome::Locked) {
            t.soon = earliest(t.soon, Some(now));
        }
    }

    pub fn set_suspended(&mut self, on: bool, now: i64) {
        self.tick(now);
        if self.suspended && !on {
            for t in self.tools.iter_mut().filter(|t| {
                t.enabled
                    && !t.running
                    && !matches!(t.outcome, Some(Outcome::Locked | Outcome::Transient))
            }) {
                if t.started.is_none_or(|s| now - s > BUSY_INTERVAL) {
                    t.soon = earliest(t.soon, Some(now + WAKE_DELAY));
                }
            }
            self.hold_until = Some(now + WAKE_DELAY);
        }
        self.suspended = on;
    }

    pub fn finished(
        &mut self,
        provider: ProviderId,
        outcome: Outcome,
        next_reset: Option<i64>,
        jitter: f64,
        now: i64,
    ) {
        self.tick(now);
        let t = self.tool(provider);
        if let Some(started) = t.started.filter(|_| t.running) {
            if t.quiet.len() == QUIET_KEPT {
                t.quiet.remove(0);
            }
            t.quiet.push((started, now + SELF_WRITE_GRACE));
        }
        t.running = false;
        t.outcome = Some(outcome);
        if outcome == Outcome::Transient {
            t.failures += 1;
            let base = BACKOFF_MINUTES[(t.failures - 1).min(BACKOFF_MINUTES.len() - 1)] * MINUTE;
            let factor = 1.0 + jitter.clamp(-JITTER, JITTER);
            t.retry_at = Some(now + (base as f64 * factor).round() as i64);
        } else {
            t.failures = 0;
            t.retry_at = None;
        }
        t.reset_at = next_reset.filter(|_| outcome == Outcome::Ok);
        if let Some(unlock) = t.queued.take() {
            t.manual = Some(unlock);
            t.soon = Some(now);
        }
        t.refreshing &= t.manual.is_some();
    }

    fn due(&self, provider: ProviderId, now: i64) -> Option<i64> {
        let t = &self.tools[provider.index()];
        if !t.enabled || t.running {
            return None;
        }
        let regular = match (t.outcome, t.started) {
            (Some(Outcome::Ok), Some(s)) => {
                let next = match (t.activity.filter(|&a| a > s), t.active_since) {
                    (Some(a), Some(first)) => (a + SETTLE)
                        .min(first + BUSY_INTERVAL)
                        .max(s + BUSY_INTERVAL),
                    _ if provider == ProviderId::Opencode => s + OPENCODE_INTERVAL,
                    _ if t.activity.is_some_and(|a| now - a < ACTIVE_WINDOW) => s + BUSY_INTERVAL,
                    _ => s + IDLE_INTERVAL,
                };
                earliest(Some(next), t.reset_at.map(|r| r + RESET_DELAY))
            }
            (Some(Outcome::Transient), _) => t.retry_at,
            (Some(Outcome::Problem), Some(s)) => Some(s + IDLE_INTERVAL),
            _ => None,
        };
        earliest(t.soon, regular)
    }

    pub fn poll(&mut self, now: i64) -> Plan {
        self.tick(now);
        let mut plan = Plan::default();
        if self.suspended {
            return plan;
        }
        for provider in ProviderId::ALL {
            let Some(due) = self.due(provider, now) else {
                continue;
            };
            let due = due.max(self.hold_until.unwrap_or(due));
            if due > now {
                plan.wake_at = earliest(plan.wake_at, Some(due));
                continue;
            }
            let t = self.tool(provider);
            plan.start.push(Start {
                provider,
                manual: t.manual.is_some(),
                unlock: t.manual == Some(true),
            });
            t.running = true;
            t.started = Some(now);
            t.soon = None;
            t.manual = None;
            t.active_since = None;
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Trouble;

    const C: ProviderId = ProviderId::Claude;
    const T0: i64 = 1_000_000_000;

    fn started(plan: &Plan) -> Vec<ProviderId> {
        plan.start.iter().map(|s| s.provider).collect()
    }

    fn only(provider: ProviderId) -> Poller {
        let mut p = Poller::new();
        p.set_enabled(provider, true, T0);
        p
    }

    fn run_once(p: &mut Poller, provider: ProviderId, now: i64, outcome: Outcome) {
        assert_eq!(started(&p.poll(now)), [provider], "at {now}");
        p.finished(provider, outcome, None, 0.0, now + SECOND);
    }

    #[test]
    fn outcomes_from_snapshots() {
        let ok = SnapshotDTO::ok(C, 0);
        assert_eq!(Outcome::of(&ok), Outcome::Ok);
        let t = SnapshotDTO::failed(C, true, Trouble::transient("x"));
        assert_eq!(Outcome::of(&t), Outcome::Transient);
        let a = SnapshotDTO::failed(C, true, Trouble::auth("x"));
        assert_eq!(Outcome::of(&a), Outcome::Problem);
        let u = SnapshotDTO::failed(C, true, Trouble::unsupported("x"));
        assert_eq!(Outcome::of(&u), Outcome::Problem);
        let mut l = t.clone();
        l.locked = true;
        assert_eq!(Outcome::of(&l), Outcome::Locked);
    }

    #[test]
    fn a_stale_answer_to_a_passing_error_backs_off() {
        let mut snap = SnapshotDTO::ok(C, 0);
        snap.stale = true;
        snap.note(Trouble::transient("x"));
        assert_eq!(Outcome::of(&snap), Outcome::Transient);
        let mut fresh = snap.clone();
        fresh.stale = false;
        assert_eq!(Outcome::of(&fresh), Outcome::Ok);
        let mut setup = snap.clone();
        setup.note(Trouble::setup("x"));
        assert_eq!(Outcome::of(&setup), Outcome::Ok);

        let mut p = only(C);
        run_once(&mut p, C, T0, Outcome::of(&snap));
        let first = T0 + SECOND + MINUTE;
        assert_eq!(p.poll(first - 1).wake_at, Some(first));
        run_once(&mut p, C, first, Outcome::of(&snap));
        let second = first + SECOND + 2 * MINUTE;
        assert_eq!(p.poll(second - 1).wake_at, Some(second));
        run_once(&mut p, C, second, Outcome::of(&fresh));
        assert_eq!(p.poll(second + MINUTE).wake_at, Some(second + 20 * MINUTE));
    }

    #[test]
    fn idle_and_active_intervals() {
        let mut p = only(C);
        let plan = p.poll(T0);
        assert_eq!(
            plan.start,
            [Start {
                provider: C,
                manual: false,
                unlock: false
            }]
        );
        assert_eq!(p.poll(T0).start, []);
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 5 * SECOND);
        assert_eq!(p.poll(T0 + 10 * SECOND).wake_at, Some(T0 + 20 * MINUTE));

        p.activity(C, T0 + MINUTE);
        let plan = p.poll(T0 + MINUTE);
        assert_eq!(plan.wake_at, Some(T0 + 3 * MINUTE));
        p.activity(C, T0 + 170 * SECOND);
        assert_eq!(p.poll(T0 + 170 * SECOND).wake_at, Some(T0 + 200 * SECOND));
        run_once(&mut p, C, T0 + 200 * SECOND, Outcome::Ok);
        assert_eq!(p.poll(T0 + 201 * SECOND).wake_at, Some(T0 + 380 * SECOND));
        run_once(&mut p, C, T0 + 380 * SECOND, Outcome::Ok);
        let later = T0 + 170 * SECOND + ACTIVE_WINDOW;
        assert_eq!(p.poll(later).wake_at, Some(T0 + 380 * SECOND + 20 * MINUTE));
    }

    #[test]
    fn activity_waits_for_quiet_and_keeps_three_minutes_apart() {
        let mut p = only(C);
        run_once(&mut p, C, T0, Outcome::Ok);
        p.activity(C, T0 + 4 * MINUTE);
        assert_eq!(
            p.poll(T0 + 4 * MINUTE).wake_at,
            Some(T0 + 4 * MINUTE + 30 * SECOND)
        );
        p.activity(C, T0 + 4 * MINUTE + 20 * SECOND);
        assert_eq!(
            p.poll(T0 + 4 * MINUTE + 30 * SECOND).wake_at,
            Some(T0 + 4 * MINUTE + 50 * SECOND)
        );
        run_once(&mut p, C, T0 + 4 * MINUTE + 50 * SECOND, Outcome::Ok);
        p.activity(C, T0 + 5 * MINUTE);
        assert_eq!(
            p.poll(T0 + 5 * MINUTE + 30 * SECOND).wake_at,
            Some(T0 + 7 * MINUTE + 50 * SECOND)
        );
        p.activity(C, T0 + 8 * MINUTE + 5 * SECOND);
        assert_eq!(started(&p.poll(T0 + 8 * MINUTE + 10 * SECOND)), [C]);
    }

    #[test]
    fn files_written_by_the_query_itself_are_not_activity() {
        let k = ProviderId::Kiro;
        let mut p = only(k);
        assert_eq!(started(&p.poll(T0)), [k]);
        p.activity(k, T0 + 2 * SECOND);
        p.finished(k, Outcome::Ok, None, 0.0, T0 + 10 * SECOND);
        p.activity(k, T0 + 15 * SECOND);
        assert_eq!(p.poll(T0 + 30 * SECOND).wake_at, Some(T0 + 20 * MINUTE));
        assert_eq!(
            p.clone().poll(T0 + 4 * MINUTE).wake_at,
            Some(T0 + 20 * MINUTE)
        );

        p.activity(k, T0 + 16 * SECOND);
        assert_eq!(p.poll(T0 + 30 * SECOND).wake_at, Some(T0 + 3 * MINUTE));
        run_once(&mut p, k, T0 + 3 * MINUTE, Outcome::Ok);
        p.activity(k, T0 + 3 * MINUTE + 4 * SECOND);
        assert_eq!(
            p.poll(T0 + 3 * MINUTE + 10 * SECOND).wake_at,
            Some(T0 + 6 * MINUTE)
        );
        p.activity(k, T0 + 2 * SECOND);
        assert_eq!(
            p.poll(T0 + 3 * MINUTE + 10 * SECOND).wake_at,
            Some(T0 + 6 * MINUTE)
        );
    }

    #[test]
    fn a_nudge_queries_an_enabled_tool_soon() {
        let mut p = only(C);
        run_once(&mut p, C, T0, Outcome::Problem);
        p.nudge(C, T0 + MINUTE);
        assert_eq!(started(&p.poll(T0 + MINUTE)), [C]);
        p.set_enabled(C, false, T0 + 2 * MINUTE);
        p.nudge(C, T0 + 2 * MINUTE);
        assert_eq!(p.poll(T0 + 2 * MINUTE), Plan::default());
    }

    #[test]
    fn opencode_polls_every_ten_minutes() {
        let o = ProviderId::Opencode;
        let mut p = only(o);
        run_once(&mut p, o, T0, Outcome::Ok);
        assert_eq!(p.poll(T0 + SECOND).wake_at, Some(T0 + 10 * MINUTE));
    }

    #[test]
    fn failures_back_off_with_jitter() {
        let mut p = only(C);
        let mut now = T0;
        assert_eq!(started(&p.poll(now)), [C]);
        for (minutes, jitter, expect) in [
            (1, 0.0, MINUTE),
            (2, 0.1, 132 * SECOND),
            (4, -0.5, 216 * SECOND),
            (8, 0.0, 8 * MINUTE),
            (15, 0.0, 15 * MINUTE),
            (15, 0.0, 15 * MINUTE),
        ] {
            p.finished(C, Outcome::Transient, None, jitter, now);
            assert_eq!(p.poll(now).wake_at, Some(now + expect), "{minutes} min");
            now += expect;
            assert_eq!(started(&p.poll(now)), [C]);
        }
        p.finished(C, Outcome::Ok, None, 0.0, now);
        assert_eq!(p.poll(now).wake_at, Some(now + 20 * MINUTE));
        assert_eq!(started(&p.poll(now + 20 * MINUTE)), [C]);
        p.finished(C, Outcome::Transient, None, 0.0, now + 20 * MINUTE);
        assert_eq!(p.poll(now + 20 * MINUTE).wake_at, Some(now + 21 * MINUTE));
    }

    #[test]
    fn problems_wait_twenty_minutes_and_locks_wait_for_the_user() {
        let mut p = only(C);
        run_once(&mut p, C, T0, Outcome::Problem);
        assert_eq!(p.poll(T0 + SECOND).wake_at, Some(T0 + 20 * MINUTE));
        run_once(&mut p, C, T0 + 20 * MINUTE, Outcome::Locked);
        p.activity(C, T0 + 21 * MINUTE);
        assert_eq!(p.poll(T0 + 5 * 60 * MINUTE), Plan::default());

        assert!(p.request(C, false, T0 + 300 * MINUTE));
        let plan = p.poll(T0 + 300 * MINUTE);
        assert_eq!(
            plan.start,
            [Start {
                provider: C,
                manual: true,
                unlock: false
            }]
        );
        p.finished(C, Outcome::Locked, None, 0.0, T0 + 300 * MINUTE);
        assert!(p.request(C, true, T0 + 301 * MINUTE));
        let plan = p.poll(T0 + 301 * MINUTE);
        assert_eq!(
            plan.start,
            [Start {
                provider: C,
                manual: true,
                unlock: true
            }]
        );
        p.finished(C, Outcome::Locked, None, 0.0, T0 + 301 * MINUTE);
        p.lock_lifted(C, T0 + 302 * MINUTE);
        assert_eq!(
            p.poll(T0 + 302 * MINUTE).start,
            [Start {
                provider: C,
                manual: false,
                unlock: false
            }]
        );
    }

    #[test]
    fn a_passed_reset_refreshes_once_after_five_seconds() {
        let mut p = only(C);
        assert_eq!(started(&p.poll(T0)), [C]);
        p.finished(C, Outcome::Ok, Some(T0 + MINUTE), 0.0, T0);
        assert_eq!(p.poll(T0).wake_at, Some(T0 + MINUTE + 5 * SECOND));
        assert_eq!(started(&p.poll(T0 + MINUTE + 5 * SECOND)), [C]);
        p.finished(C, Outcome::Ok, None, 0.0, T0 + MINUTE + 6 * SECOND);
        assert_eq!(
            p.poll(T0 + MINUTE + 6 * SECOND).wake_at,
            Some(T0 + 21 * MINUTE + 5 * SECOND)
        );
    }

    #[test]
    fn suspend_stops_new_queries_and_resume_catches_up() {
        let mut p = Poller::new();
        p.set_enabled(C, true, T0);
        p.set_enabled(ProviderId::Kiro, true, T0);
        assert_eq!(started(&p.poll(T0)), [C, ProviderId::Kiro]);
        p.finished(C, Outcome::Ok, None, 0.0, T0);
        p.finished(ProviderId::Kiro, Outcome::Ok, None, 0.0, T0);
        p.set_suspended(true, T0 + MINUTE);
        assert!(p.request(C, false, T0 + MINUTE));
        assert_eq!(p.clone().poll(T0 + 2 * 60 * MINUTE), Plan::default());
        p.set_suspended(false, T0 + 2 * MINUTE);
        assert_eq!(
            p.poll(T0 + 2 * MINUTE).wake_at,
            Some(T0 + 2 * MINUTE + 5 * SECOND)
        );
        assert_eq!(started(&p.poll(T0 + 2 * MINUTE + 5 * SECOND)), [C]);
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 2 * MINUTE + 5 * SECOND);

        p.set_suspended(true, T0 + 3 * MINUTE);
        p.set_suspended(false, T0 + 30 * MINUTE);
        let plan = p.poll(T0 + 30 * MINUTE);
        assert_eq!(
            plan,
            Plan {
                start: Vec::new(),
                wake_at: Some(T0 + 30 * MINUTE + 5 * SECOND)
            }
        );
        assert_eq!(
            started(&p.poll(T0 + 30 * MINUTE + 5 * SECOND)),
            [C, ProviderId::Kiro]
        );
    }

    #[test]
    fn resume_keeps_a_retry_waiting_until_its_time() {
        for (ahead, starts_at) in [
            (6 * MINUTE, 6 * MINUTE),
            (5 * SECOND + 1, 5 * SECOND + 1),
            (5 * SECOND, 5 * SECOND),
            (0, 5 * SECOND),
            (-MINUTE, 5 * SECOND),
        ] {
            let mut p = only(C);
            let mut now = T0;
            for _ in 0..4 {
                assert_eq!(started(&p.poll(now)), [C]);
                p.finished(C, Outcome::Transient, None, 0.0, now);
                now = p.poll(now).wake_at.unwrap();
            }
            let retry_at = now;
            let resume = retry_at - ahead;
            p.set_suspended(true, retry_at - 7 * MINUTE);
            p.set_suspended(false, resume);
            assert_eq!(
                p.poll(resume),
                Plan {
                    start: Vec::new(),
                    wake_at: Some(resume + starts_at)
                },
                "{ahead}"
            );
            assert!(p.poll(resume + starts_at - 1).start.is_empty(), "{ahead}");
            assert_eq!(started(&p.poll(resume + starts_at)), [C], "{ahead}");
        }
    }

    #[test]
    fn resume_leaves_a_locked_tool_to_a_changed_program_or_a_request() {
        let locked = || {
            let mut p = only(C);
            run_once(&mut p, C, T0, Outcome::Locked);
            p.set_suspended(true, T0 + MINUTE);
            p
        };
        let resume = T0 + 30 * MINUTE;

        let mut p = locked();
        p.set_suspended(false, resume);
        assert_eq!(p.poll(resume), Plan::default());
        assert_eq!(p.poll(resume + 60 * MINUTE), Plan::default());

        let mut changed = locked();
        changed.set_suspended(false, resume);
        changed.lock_lifted(C, resume);
        assert_eq!(changed.poll(resume).wake_at, Some(resume + 5 * SECOND));
        assert_eq!(started(&changed.poll(resume + 5 * SECOND)), [C]);

        let mut asked = locked();
        assert!(asked.request(C, true, T0 + 2 * MINUTE));
        asked.set_suspended(false, resume);
        assert_eq!(
            asked.poll(resume + 5 * SECOND).start,
            [Start {
                provider: C,
                manual: true,
                unlock: true
            }]
        );

        let mut back = locked();
        back.set_suspended(false, T0 - 30 * MINUTE);
        assert_eq!(back.poll(T0), Plan::default());
    }

    #[test]
    fn resume_does_not_repeat_a_query_still_running() {
        for outcome in [Outcome::Ok, Outcome::Transient, Outcome::Locked] {
            let mut p = only(C);
            assert_eq!(started(&p.poll(T0)), [C]);
            p.set_suspended(true, T0 + SECOND);
            p.set_suspended(false, T0 + 10 * MINUTE);
            p.finished(C, outcome, None, 0.0, T0 + 10 * MINUTE + SECOND);
            assert!(
                p.poll(T0 + 10 * MINUTE + 5 * SECOND).start.is_empty(),
                "{outcome:?}"
            );
        }
    }

    #[test]
    fn manual_requests_merge_and_cool_down() {
        let mut p = only(C);
        assert_eq!(started(&p.poll(T0)), [C]);
        assert!(p.is_running(C));
        assert!(p.request(C, false, T0 + SECOND));
        assert!(!p.request(C, true, T0 + 2 * SECOND));
        assert!(p.request(C, true, T0 + 12 * SECOND));
        assert_eq!(p.poll(T0 + 13 * SECOND).start, []);
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 14 * SECOND);
        assert!(!p.is_running(C));
        let plan = p.poll(T0 + 14 * SECOND);
        assert_eq!(
            plan.start,
            [Start {
                provider: C,
                manual: true,
                unlock: true
            }]
        );
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 15 * SECOND);
        assert_eq!(p.poll(T0 + 15 * SECOND).start, []);
        assert!(!p.request(C, false, T0 + 20 * SECOND));
        assert!(p.request(C, false, T0 + 23 * SECOND));
        assert_eq!(
            p.poll(T0 + 23 * SECOND).start,
            [Start {
                provider: C,
                manual: true,
                unlock: false
            }]
        );
    }

    #[test]
    fn a_clock_set_back_forgets_future_times_and_queries_again() {
        let (x, k, o, l) = (
            ProviderId::Codex,
            ProviderId::Kiro,
            ProviderId::Opencode,
            ProviderId::Antigravity,
        );
        let late = T0 + 5 * 60 * MINUTE;
        let mut p = Poller::new();
        for id in [C, x, l, k, o] {
            p.set_enabled(id, true, late);
        }
        assert_eq!(started(&p.poll(late)), [C, x, l, k, o]);
        p.finished(C, Outcome::Transient, None, 0.0, late + SECOND);
        p.finished(x, Outcome::Ok, Some(late + MINUTE), 0.0, late + SECOND);
        p.finished(l, Outcome::Locked, None, 0.0, late + SECOND);
        p.finished(k, Outcome::Ok, None, 0.0, late + SECOND);
        assert!(p.request(k, false, late + 2 * SECOND));
        assert_eq!(started(&p.poll(late + 2 * SECOND)), [k]);
        p.finished(k, Outcome::Ok, None, 0.0, late + 3 * SECOND);
        p.activity(k, late + 30 * SECOND);
        p.activity(x, late + 30 * SECOND);
        p.set_suspended(true, late + 31 * SECOND);
        p.set_suspended(false, late + 32 * SECOND);

        assert!(p.request(k, false, T0));
        let plan = p.poll(T0);
        assert_eq!(started(&plan), [C, x, k]);
        assert!(plan.start.iter().any(|s| s.provider == k && s.manual));
        assert!(p.is_running(o));
        assert_eq!(p.poll(T0 + SECOND), Plan::default());
        assert!(!p.request(k, false, T0 - 30 * SECOND));

        for id in [C, x, k, o] {
            p.finished(id, Outcome::Ok, None, 0.0, T0 + 2 * SECOND);
        }
        assert_eq!(p.poll(T0 + 3 * SECOND).wake_at, Some(T0 + 10 * MINUTE));
        assert_eq!(started(&p.poll(T0 + 10 * MINUTE)), [o]);
        assert_eq!(started(&p.poll(T0 + 20 * MINUTE)), [C, x, k]);
    }

    #[test]
    fn disabled_tools_are_skipped_and_enabling_queries_at_once() {
        let mut p = Poller::new();
        assert_eq!(p.poll(T0), Plan::default());
        assert!(!p.request(C, false, T0));
        p.set_enabled(C, true, T0);
        run_once(&mut p, C, T0, Outcome::Ok);
        p.set_enabled(C, false, T0 + MINUTE);
        assert_eq!(p.poll(T0 + 60 * MINUTE), Plan::default());
        p.set_enabled(C, true, T0 + 61 * MINUTE);
        assert_eq!(started(&p.poll(T0 + 61 * MINUTE)), [C]);
    }

    #[test]
    fn a_refresh_is_pending_until_every_accepted_tool_answers() {
        let x = ProviderId::Codex;
        let mut p = Poller::new();
        p.set_enabled(C, true, T0);
        p.set_enabled(x, true, T0);
        assert!(p.pending().is_empty());
        assert!(!p.refresh(ProviderId::Kiro, T0));
        assert!(p.pending().is_empty());
        assert!(p.refresh(C, T0));
        assert!(p.refresh(x, T0));
        assert_eq!(p.pending(), [C, x]);
        assert_eq!(started(&p.poll(T0)), [C, x]);
        assert!(!p.refresh(C, T0 + SECOND));
        assert_eq!(p.pending(), [C, x]);
        p.finished(C, Outcome::Transient, None, 0.0, T0 + 2 * SECOND);
        assert_eq!(p.pending(), [x]);
        p.finished(x, Outcome::Ok, None, 0.0, T0 + 3 * SECOND);
        assert!(p.pending().is_empty());
        assert!(!p.refresh(C, T0 + 4 * SECOND));
        assert!(p.pending().is_empty());
    }

    #[test]
    fn a_refresh_behind_a_running_query_waits_for_the_reserved_one() {
        let mut p = only(C);
        assert_eq!(started(&p.poll(T0)), [C]);
        assert!(p.refresh(C, T0 + SECOND));
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 2 * SECOND);
        assert_eq!(p.pending(), [C]);
        assert_eq!(started(&p.poll(T0 + 2 * SECOND)), [C]);
        assert_eq!(p.pending(), [C]);
        p.finished(C, Outcome::Problem, None, 0.0, T0 + 3 * SECOND);
        assert!(p.pending().is_empty());
        assert_eq!(p.poll(T0 + 3 * SECOND).start, []);
    }

    #[test]
    fn switching_a_tool_off_drops_it_from_the_refresh() {
        let mut p = only(C);
        assert!(p.refresh(C, T0));
        assert_eq!(started(&p.poll(T0)), [C]);
        p.set_enabled(C, false, T0 + SECOND);
        assert!(p.pending().is_empty());
        p.set_enabled(C, true, T0 + 2 * SECOND);
        assert!(p.pending().is_empty());
        p.finished(C, Outcome::Ok, None, 0.0, T0 + 3 * SECOND);
        assert!(p.pending().is_empty());
    }

    #[test]
    fn retries_and_automatic_queries_are_not_a_refresh() {
        let mut p = only(C);
        assert_eq!(started(&p.poll(T0)), [C]);
        p.finished(C, Outcome::Ok, None, 0.0, T0);
        assert!(p.request(C, true, T0 + MINUTE));
        p.nudge(C, T0 + MINUTE);
        assert!(p.pending().is_empty());
        assert_eq!(started(&p.poll(T0 + MINUTE)), [C]);
        assert!(p.pending().is_empty());
    }
}
