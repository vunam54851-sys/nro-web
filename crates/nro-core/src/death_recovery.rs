//! Per-account recovery. The deadline starts only after a revive/return packet
//! was successfully written, never from repeated death notifications.
use tokio::time::Instant;

#[derive(Debug, Clone, Default)]
enum Phase {
    #[default]
    Idle,
    Reviving {
        since: Instant,
    },
    Returning {
        since: Instant,
    },
    Login,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecoveryAction {
    None,
    Revive,
    ReturnHome,
    Reconnect,
    Recovered,
    Cancel,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DeathRecovery {
    phase: Phase,
    alive: Option<bool>,
    map_received: bool,
}

impl DeathRecovery {
    pub(crate) fn is_blocking(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    pub(crate) fn waiting_login(&self) -> bool {
        matches!(self.phase, Phase::Login)
    }

    pub(crate) fn new_session(&mut self, was_dead: bool) {
        if self.is_blocking() || was_dead {
            self.phase = Phase::Login;
            self.alive = None;
            self.map_received = false;
        } else {
            *self = Self::default();
        }
    }

    pub(crate) fn note_life(&mut self, alive: bool) {
        self.alive = Some(alive);
    }

    pub(crate) fn note_map(&mut self, map_id: u8) {
        match self.phase {
            Phase::Returning { .. } => self.map_received = matches!(map_id, 21..=23),
            Phase::Login => self.map_received = true,
            _ => {}
        }
    }

    pub(crate) fn sent_revive(&mut self, now: Instant) {
        if matches!(self.phase, Phase::Idle | Phase::Login) {
            self.phase = Phase::Reviving { since: now };
            self.alive = Some(false);
        }
    }

    pub(crate) fn sent_return(&mut self, now: Instant) {
        let since = match self.phase {
            Phase::Reviving { since } | Phase::Returning { since } => since,
            _ => now,
        };
        self.phase = Phase::Returning { since };
        self.alive = Some(false);
        self.map_received = false;
    }

    pub(crate) fn reconnecting(&mut self) {
        self.phase = Phase::Login;
        self.alive = None;
        self.map_received = false;
    }

    pub(crate) fn finish(&mut self) {
        self.phase = Phase::Idle;
    }

    pub(crate) fn action(
        &self,
        now: Instant,
        dead: bool,
        ready: bool,
        enabled: bool,
    ) -> RecoveryAction {
        use RecoveryAction::*;
        if !enabled {
            return if self.is_blocking() { Cancel } else { None };
        }
        if !ready {
            return None;
        }
        let alive = !dead && self.alive == Some(true);
        match self.phase {
            Phase::Idle if dead => Revive,
            Phase::Reviving { .. } if alive => Recovered,
            Phase::Returning { .. } | Phase::Login if alive && self.map_received => Recovered,
            Phase::Reviving { since } | Phase::Returning { since }
                if now.saturating_duration_since(since).as_millis() >= 5000 =>
            {
                Reconnect
            }
            Phase::Reviving { since }
                if now.saturating_duration_since(since).as_millis() >= 2000 =>
            {
                ReturnHome
            }
            Phase::Login if self.alive == Some(false) => Revive,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn deadline_starts_at_first_sent_command_and_duplicate_death_never_resets_it() {
        let mut recovery = DeathRecovery::default();
        let now = Instant::now();
        assert_eq!(
            recovery.action(now, false, true, true),
            RecoveryAction::None
        );
        assert_eq!(
            recovery.action(now, true, false, true),
            RecoveryAction::None
        );
        recovery.note_life(false);
        assert_eq!(
            recovery.action(now + Duration::from_secs(60), true, true, true),
            RecoveryAction::Revive
        );
        let sent = now + Duration::from_secs(60);
        recovery.sent_revive(sent);
        assert_eq!(
            recovery.action(sent + Duration::from_millis(1999), true, true, true),
            RecoveryAction::None
        );
        recovery.note_life(false);
        recovery.sent_revive(sent + Duration::from_secs(1));
        assert_eq!(
            recovery.action(sent + Duration::from_secs(2), true, true, true),
            RecoveryAction::ReturnHome
        );
        recovery.sent_return(sent + Duration::from_secs(2));
        recovery.sent_return(sent + Duration::from_secs(4));
        assert_eq!(
            recovery.action(sent + Duration::from_millis(4999), true, true, true),
            RecoveryAction::None
        );
        assert_eq!(
            recovery.action(sent + Duration::from_secs(5), true, true, true),
            RecoveryAction::Reconnect
        );
    }

    #[test]
    fn confirmed_revive_cancels_fallback_but_unconfirmed_life_cannot() {
        let now = Instant::now();
        let mut recovery = DeathRecovery::default();
        recovery.sent_revive(now);
        assert_eq!(
            recovery.action(now + Duration::from_secs(1), false, true, true),
            RecoveryAction::None
        );
        recovery.note_life(true);
        assert_eq!(
            recovery.action(now + Duration::from_secs(1), false, true, true),
            RecoveryAction::Recovered
        );
        recovery.finish();
        assert!(!recovery.is_blocking());
        assert_eq!(
            recovery.action(now + Duration::from_secs(8), false, true, true),
            RecoveryAction::None
        );
    }

    #[test]
    fn return_requires_fresh_home_map_and_life_in_either_packet_order() {
        let now = Instant::now();
        for map_first in [true, false] {
            let mut recovery = DeathRecovery::default();
            recovery.note_life(true);
            recovery.note_map(21);
            recovery.sent_return(now);
            if map_first {
                recovery.note_map(21);
            } else {
                recovery.note_life(true);
            }
            assert_eq!(
                recovery.action(now, false, true, true),
                RecoveryAction::None
            );
            if map_first {
                recovery.note_life(true);
            } else {
                recovery.note_map(21);
            }
            assert_eq!(
                recovery.action(now, false, true, true),
                RecoveryAction::Recovered
            );
        }
        let mut recovery = DeathRecovery::default();
        recovery.sent_return(now);
        recovery.note_life(true);
        recovery.note_map(5);
        assert_eq!(
            recovery.action(now + Duration::from_secs(5), false, true, true),
            RecoveryAction::Reconnect
        );
    }

    #[test]
    fn reconnect_drops_old_life_map_and_requires_complete_new_session() {
        let now = Instant::now();
        let mut recovery = DeathRecovery::default();
        recovery.sent_return(now);
        recovery.note_life(true);
        recovery.note_map(21);
        recovery.reconnecting();
        recovery.new_session(true);
        assert!(recovery.waiting_login());
        recovery.note_map(5);
        assert_eq!(
            recovery.action(now, false, true, true),
            RecoveryAction::None
        );
        recovery.note_life(true);
        assert_eq!(
            recovery.action(now, false, false, true),
            RecoveryAction::None
        );
        assert_eq!(
            recovery.action(now, false, true, true),
            RecoveryAction::Recovered
        );
        recovery.note_life(false);
        assert_eq!(
            recovery.action(now, true, true, true),
            RecoveryAction::Revive
        );
        assert_eq!(
            recovery.action(now, true, true, false),
            RecoveryAction::Cancel
        );
    }
}
