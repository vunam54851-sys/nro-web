//! Per-account intent: manual stop cancels recovery, self-stop starts a new run.
use nro_autos::{AutoKind, AutoRunStatus};
use tokio::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub(crate) struct AutoRecovery {
    desired: Option<AutoKind>,
    stopped_since: Option<Instant>,
    healthy_since: Option<Instant>,
    attempts: u8,
}

impl AutoRecovery {
    pub fn start(&mut self, kind: AutoKind) {
        *self = Self::default();
        self.desired = (kind != AutoKind::None).then_some(kind);
    }

    pub fn pending(&self, now: Instant) -> Option<(u64, u8)> {
        self.stopped_since.map(|since| {
            let elapsed_ms = now.duration_since(since).as_millis() as u64;
            (
                20000u64.saturating_sub(elapsed_ms).div_ceil(1000),
                self.attempts,
            )
        })
    }

    pub fn tick(
        &mut self,
        now: Instant,
        eligible: bool,
        status: &AutoRunStatus,
    ) -> Option<(AutoKind, bool)> {
        let kind = self.desired?;
        if !eligible {
            self.stopped_since = None;
            self.healthy_since = None;
            return None;
        }
        if matches!(status, AutoRunStatus::Stopped { .. }) {
            self.healthy_since = None;
            let since = *self.stopped_since.get_or_insert(now);
            if now.duration_since(since) >= Duration::from_secs(20) {
                self.stopped_since = None;
                let reconnect = self.attempts >= 2;
                self.attempts = if reconnect { 0 } else { self.attempts + 1 };
                return Some((kind, reconnect));
            }
        } else {
            self.stopped_since = None;
            if matches!(status, AutoRunStatus::Running { .. }) {
                let since = *self.healthy_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_secs(20) {
                    self.attempts = 0;
                }
            } else {
                self.healthy_since = None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stopped() -> AutoRunStatus {
        AutoRunStatus::Stopped {
            kind: AutoKind::AutoGop,
            reason: "fixture".into(),
        }
    }
    #[test]
    fn two_retries_then_reconnect_each_after_twenty_seconds() {
        let mut recovery = AutoRecovery::default();
        recovery.start(AutoKind::AutoGop);
        let mut now = Instant::now();
        for reconnect in [false, false, true, false] {
            assert_eq!(recovery.tick(now, true, &stopped()), None);
            assert_eq!(
                recovery.tick(now + Duration::from_millis(19999), true, &stopped()),
                None
            );
            now += Duration::from_secs(20);
            assert_eq!(
                recovery.tick(now, true, &stopped()),
                Some((AutoKind::AutoGop, reconnect))
            );
        }
    }
    #[test]
    fn manual_stop_offline_and_paused_never_restart() {
        let mut recovery = AutoRecovery::default();
        let now = Instant::now();
        assert_eq!(recovery.tick(now, true, &stopped()), None);
        recovery.start(AutoKind::AutoGop);
        recovery.tick(now, true, &stopped());
        assert_eq!(
            recovery.tick(now + Duration::from_secs(50), false, &stopped()),
            None
        );
        assert_eq!(
            recovery.tick(now + Duration::from_secs(51), true, &stopped()),
            None
        );
        let paused = AutoRunStatus::Paused {
            kind: AutoKind::AutoGop,
            reason: "NPC/capsule/death".into(),
        };
        assert_eq!(
            recovery.tick(now + Duration::from_secs(100), true, &paused),
            None
        );
        recovery = AutoRecovery::default();
        assert_eq!(
            recovery.tick(now + Duration::from_secs(200), true, &stopped()),
            None
        );
    }
    #[test]
    fn healthy_run_resets_budget_and_accounts_are_independent() {
        let mut a = AutoRecovery::default();
        a.start(AutoKind::AutoGop);
        let mut b = a.clone();
        let now = Instant::now();
        a.tick(now, true, &stopped());
        a.tick(now + Duration::from_secs(20), true, &stopped());
        assert_eq!(a.attempts, 1);
        assert_eq!(b.attempts, 0);
        let running = AutoRunStatus::Running {
            kind: AutoKind::AutoGop,
            step: String::new(),
            progress: String::new(),
        };
        a.tick(now + Duration::from_secs(21), true, &running);
        a.tick(now + Duration::from_secs(41), true, &running);
        assert_eq!(a.attempts, 0);
        b.start(AutoKind::None);
        assert_eq!(b.tick(now, true, &stopped()), None);
    }
}
