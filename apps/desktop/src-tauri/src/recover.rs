use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
const QUICK: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    #[cfg_attr(not(windows), allow(dead_code))]
    Page,
    Browser,
}

#[derive(Debug, Default)]
pub struct Recovery {
    recent: Vec<Instant>,
    rebuilding: bool,
}

impl Recovery {
    pub fn reload(&mut self, now: Instant) -> Option<Duration> {
        (!self.rebuilding).then(|| self.wait(now))
    }

    pub fn rebuild(&mut self, now: Instant) -> Option<Duration> {
        if std::mem::replace(&mut self.rebuilding, true) {
            return None;
        }
        Some(self.wait(now))
    }

    pub fn rebuilt(&mut self) {
        self.rebuilding = false;
    }

    fn wait(&mut self, now: Instant) -> Duration {
        self.recent
            .retain(|t| now.saturating_duration_since(*t) < WINDOW);
        self.recent.push(now);
        if self.recent.len() > QUICK {
            WINDOW
        } else {
            Duration::ZERO
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_failures_slow_down_and_recover_later() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut r = Recovery::default();
        for s in [0, 1, 2] {
            assert_eq!(r.reload(at(s)), Some(Duration::ZERO));
        }
        assert_eq!(r.reload(at(3)), Some(WINDOW));
        assert_eq!(r.reload(at(70)), Some(Duration::ZERO));
    }

    #[test]
    fn one_browser_loss_rebuilds_once_for_every_window() {
        let now = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(r.rebuild(now), Some(Duration::ZERO));
        assert_eq!(r.rebuild(now), None);
        assert_eq!(r.reload(now), None);
        r.rebuilt();
        assert_eq!(r.reload(now), Some(Duration::ZERO));
        assert_eq!(r.rebuild(now), Some(Duration::ZERO));
    }
}
