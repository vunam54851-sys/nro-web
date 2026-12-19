//! Auto GD death recovery and recovery-driven rendezvous relocation.

use nro_protocol::ZoneInfo;
use serde::{Deserialize, Serialize};

use crate::manager::{AccountCommand, AccountManager};
use crate::state::AccountSnapshot;
use crate::trade_coordinator::map_matches;

const ANCHOR_DEATH_LIMIT: u8 = 4;
const REVIVE_GRACE_MS: u64 = 2_000;
const RETURN_TIMEOUT_MS: u64 = 5_000;
const ZONE_LIST_TIMEOUT_MS: u64 = 3_500;
const ZONE_LIST_ATTEMPTS: u8 = 3;
const RETRY_COOLDOWN_MS: u64 = 30_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TradeRecoveryDecision {
    Ready,
    Waiting(String),
    Relocate(i8),
    Interrupted(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TradeRecovery {
    anchor_deaths: u8,
    pending_zone: Option<i8>,
    #[serde(skip)]
    anchor: LifeRecovery,
    #[serde(skip)]
    peer: LifeRecovery,
    #[serde(skip)]
    zone_request: Option<ZoneRequest>,
    #[serde(skip)]
    rejected_zones: Vec<i8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LifeRecovery {
    account: String,
    observed: Option<(u64, bool)>,
    phase: LifePhase,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum LifePhase {
    #[default]
    Idle,
    Revive {
        sent_at: u64,
    },
    ReturnHome {
        sent_at: u64,
        map_seq: u64,
    },
    Retry {
        started_at: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ZoneRequest {
    anchor_id: String,
    map_seq: u64,
    list_seq: u64,
    sent_at: u64,
    attempts: u8,
}

impl TradeRecovery {
    pub(crate) fn persistent(&self) -> Self {
        Self {
            anchor_deaths: self.anchor_deaths,
            pending_zone: self.pending_zone,
            ..Self::default()
        }
    }

    /// Take a baseline at run start, without counting pre-existing deaths.
    pub(crate) fn seed_anchor(&mut self, snap: &AccountSnapshot) {
        self.anchor = LifeRecovery {
            account: snap.account_id.clone(),
            observed: Some((snap.death_seq, snap.is_dead)),
            ..LifeRecovery::default()
        };
    }

    pub(crate) fn needs_relocation(&self) -> bool {
        self.anchor_deaths >= ANCHOR_DEATH_LIMIT || self.pending_zone.is_some()
    }

    pub(crate) fn pending_zone(&self) -> Option<i8> {
        self.pending_zone
    }

    /// Call only after a live anchor snapshot confirms arrival on the new
    /// rendezvous map and zone. A proposed zone alone is not confirmation.
    pub(crate) fn confirm_zone(&mut self, zone: i8) -> bool {
        if self.pending_zone != Some(zone) {
            return false;
        }
        self.pending_zone = None;
        self.rejected_zones.clear();
        self.anchor_deaths = 0;
        true
    }

    /// Reselect after travel fails, keeping the death threshold active.
    pub(crate) fn reject_zone(&mut self, zone: i8) -> bool {
        if self.pending_zone != Some(zone) {
            return false;
        }
        self.pending_zone = None;
        self.zone_request = None;
        if !self.rejected_zones.contains(&zone) {
            self.rejected_zones.push(zone);
        }
        true
    }

    pub(crate) fn tick(
        &mut self,
        now: u64,
        mgr: &AccountManager,
        anchor: &AccountSnapshot,
        peer: Option<&AccountSnapshot>,
        target_map: &str,
        target_zone: i8,
    ) -> TradeRecoveryDecision {
        self.tick_with(now, anchor, peer, target_map, target_zone, |id, cmd| {
            mgr.send(id, cmd);
        })
    }

    fn tick_with(
        &mut self,
        now: u64,
        anchor: &AccountSnapshot,
        peer: Option<&AccountSnapshot>,
        target_map: &str,
        target_zone: i8,
        mut send: impl FnMut(&str, AccountCommand),
    ) -> TradeRecoveryDecision {
        use TradeRecoveryDecision::*;

        let previous_seq = (self.anchor.account == anchor.account_id)
            .then(|| self.anchor.observed.map(|(seq, _)| seq))
            .flatten();
        let anchor_deaths = self.anchor.observe(anchor);
        if self.pending_zone.is_none() && anchor_deaths > 0 {
            let in_target = |map: &str, zone| zone == target_zone && map_matches(map, target_map);
            let count = match previous_seq {
                Some(seq) if seq < anchor.death_seq => anchor
                    .recent_deaths
                    .iter()
                    .filter(|death| death.seq > seq && in_target(&death.map_name, death.zone_id))
                    .count() as u8,
                _ => u8::from(anchor.is_dead && in_target(&anchor.map_name, anchor.zone_id)),
            };
            self.anchor_deaths = self.anchor_deaths.saturating_add(count);
        }
        let anchor_life = self.anchor.tick(now, anchor, anchor_deaths, &mut send);
        let peer_life = if let Some(peer) = peer {
            let deaths = self.peer.observe(peer);
            self.peer.tick(now, peer, deaths, &mut send)
        } else {
            self.peer = LifeRecovery::default();
            Ready
        };
        // Process commands for both accounts even if one needs to wait.
        for life in [&anchor_life, &peer_life] {
            if let Interrupted(reason) = life {
                return Interrupted(reason.clone());
            }
        }
        for life in [anchor_life, peer_life] {
            if matches!(life, Waiting(_)) {
                self.zone_request = None;
                return life;
            }
        }

        if let Some(zone) = self.pending_zone {
            return Relocate(zone);
        }
        if !self.needs_relocation() {
            return Ready;
        }
        if !ready(anchor) || !map_matches(&anchor.map_name, target_map) {
            // The coordinator must bring the live anchor back to the target map
            // before we can ask its server for this map's zones.
            self.zone_request = None;
            return Ready;
        }

        if self.zone_request.as_ref().is_some_and(|req| {
            req.map_seq != anchor.trade_map_seq || req.anchor_id != anchor.account_id
        }) {
            self.zone_request = None;
        }
        let attempts = if let Some(req) = &self.zone_request {
            let fresh_list = (req.list_seq != anchor.zone_list_seq)
                .then_some(anchor.last_zone_list.as_deref())
                .flatten();
            if let Some(zones) = fresh_list {
                if let Some(zone) =
                    choose_zone(zones, target_zone, anchor.zone_id, &self.rejected_zones)
                {
                    self.pending_zone = Some(zone);
                    self.zone_request = None;
                    return Relocate(zone);
                }
            }
            // Retry at bounded intervals even if the server replied immediately
            // with a full or empty list.
            if now.saturating_sub(req.sent_at) < ZONE_LIST_TIMEOUT_MS {
                return Waiting("Đang tìm khu giao dịch khác còn chỗ...".into());
            }
            if req.attempts >= ZONE_LIST_ATTEMPTS {
                if now.saturating_sub(req.sent_at) < ZONE_LIST_TIMEOUT_MS + RETRY_COOLDOWN_MS {
                    return Waiting(
                        "Chưa có khu khác còn chỗ; sẽ thử lại sau khi chờ 30 giây.".into(),
                    );
                }
                self.rejected_zones.clear();
                0
            } else {
                req.attempts
            }
        } else {
            0
        };
        self.zone_request = Some(ZoneRequest {
            anchor_id: anchor.account_id.clone(),
            map_seq: anchor.trade_map_seq,
            list_seq: anchor.zone_list_seq,
            sent_at: now,
            attempts: attempts + 1,
        });
        send(&anchor.account_id, AccountCommand::RequestZoneList);
        Waiting(format!(
            "Đang tải danh sách khu của {target_map} (lần {}/{ZONE_LIST_ATTEMPTS})...",
            attempts + 1,
        ))
    }
}

fn ready(snap: &AccountSnapshot) -> bool {
    snap.connection.is_online() && snap.char_id != 0 && !snap.map_name.is_empty()
}

fn choose_zone(
    zones: &[ZoneInfo],
    original_zone: i8,
    current_zone: i8,
    rejected: &[i8],
) -> Option<i8> {
    zones
        .iter()
        .filter(|zone| {
            (0..=99).contains(&zone.zone_id)
                && zone.zone_id != original_zone
                && zone.zone_id != current_zone
                && !rejected.contains(&zone.zone_id)
                && zone.num_players < zone.max_players
        })
        .min_by_key(|zone| (zone.num_players, zone.zone_id))
        .map(|zone| zone.zone_id)
}

impl LifeRecovery {
    fn observe(&mut self, snap: &AccountSnapshot) -> u64 {
        if self.account != snap.account_id {
            *self = Self {
                account: snap.account_id.clone(),
                ..Self::default()
            };
        }
        if !ready(snap) {
            return 0;
        }
        let old = self.observed.replace((snap.death_seq, snap.is_dead));
        match old {
            Some((seq, was_dead)) => snap
                .death_seq
                .saturating_sub(seq)
                .max(u64::from(snap.is_dead && !was_dead)),
            None => u64::from(snap.is_dead),
        }
    }

    fn tick(
        &mut self,
        now: u64,
        snap: &AccountSnapshot,
        deaths: u64,
        send: &mut impl FnMut(&str, AccountCommand),
    ) -> TradeRecoveryDecision {
        use TradeRecoveryDecision::*;

        let id = &snap.account_id;
        if !ready(snap) && self.phase == LifePhase::Idle {
            // Ordinary disconnects still belong to coordinator travel logic.
            return Ready;
        }
        let online = ready(snap);
        if deaths > 0 && snap.is_dead {
            self.phase = LifePhase::Idle;
        }
        let wait = |message: &str| Waiting(format!("{id}: {message}"));
        match self.phase {
            LifePhase::Idle if online && snap.is_dead => {
                send(id, AccountCommand::ReviveOnSpot);
                self.phase = LifePhase::Revive { sent_at: now };
                wait("đã chết, đang thử hồi sinh tại chỗ.")
            }
            LifePhase::Idle if deaths > 0 => wait("vừa hồi sinh, đang khôi phục giao dịch."),
            LifePhase::Idle => Ready,
            LifePhase::Revive { .. } if online && !snap.is_dead => {
                self.phase = LifePhase::Idle;
                Ready
            }
            LifePhase::Revive { sent_at }
                if online && now.saturating_sub(sent_at) >= REVIVE_GRACE_MS =>
            {
                send(id, AccountCommand::ReturnTown);
                self.phase = LifePhase::ReturnHome {
                    sent_at: now,
                    map_seq: snap.trade_map_seq,
                };
                wait("chưa hồi sinh, đang về nhà.")
            }
            LifePhase::Revive { sent_at } if now.saturating_sub(sent_at) >= RETURN_TIMEOUT_MS => {
                self.phase = LifePhase::Retry { started_at: now };
                Interrupted(format!("{id}: mất kết nối khi đang hồi sinh; sẽ thử lại."))
            }
            LifePhase::Revive { .. } => wait("đang chờ máy chủ xác nhận hồi sinh."),
            LifePhase::ReturnHome { map_seq, .. }
                if online
                    && !snap.is_dead
                    && snap.trade_map_seq != map_seq
                    && matches!(snap.map_id, 21..=23) =>
            {
                self.phase = LifePhase::Idle;
                Ready
            }
            LifePhase::ReturnHome { sent_at, .. }
                if now.saturating_sub(sent_at) >= RETURN_TIMEOUT_MS =>
            {
                if online && !snap.is_dead {
                    // The original revive can arrive after the fallback was sent.
                    self.phase = LifePhase::Idle;
                    Ready
                } else {
                    self.phase = LifePhase::Retry { started_at: now };
                    Interrupted(format!(
                        "{id}: chưa hồi sinh sau khi gửi lệnh về nhà; sẽ thử lại."
                    ))
                }
            }
            LifePhase::ReturnHome { .. } => wait("đang chờ hồi sinh và tải bản đồ nhà."),
            LifePhase::Retry { .. } if online && !snap.is_dead => {
                self.phase = LifePhase::Idle;
                Ready
            }
            LifePhase::Retry { started_at }
                if online && now.saturating_sub(started_at) >= RETRY_COOLDOWN_MS =>
            {
                send(id, AccountCommand::ReviveOnSpot);
                self.phase = LifePhase::Revive { sent_at: now };
                wait("đang thử hồi sinh lại.")
            }
            LifePhase::Retry { .. } => wait("đang chờ trước khi thử hồi sinh lại."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ConnectionStatus;

    fn online(id: &str) -> AccountSnapshot {
        let mut snap = AccountSnapshot::new(
            id.into(),
            "server".into(),
            id.into(),
            String::new(),
            Default::default(),
        );
        snap.connection = ConnectionStatus::Online;
        snap.char_id = 1;
        snap.map_id = 5;
        snap.map_name = "Làng Aru".into();
        snap.zone_id = 1;
        snap
    }

    fn tick(
        recovery: &mut TradeRecovery,
        now: u64,
        anchor: &AccountSnapshot,
        peer: Option<&AccountSnapshot>,
    ) -> (TradeRecoveryDecision, Vec<(String, AccountCommand)>) {
        let mut commands = Vec::new();
        let decision = recovery.tick_with(now, anchor, peer, "Làng Aru", 1, |id, cmd| {
            commands.push((id.to_owned(), cmd));
        });
        (decision, commands)
    }

    #[test]
    fn peer_uses_bounded_revive_and_return_without_counting_toward_anchor() {
        let anchor = online("anchor");
        let mut peer = online("peer");
        let mut recovery = TradeRecovery::default();
        recovery.seed_anchor(&anchor);
        peer.set_dead(true);
        let (decision, commands) = tick(&mut recovery, 0, &anchor, Some(&peer));
        assert!(matches!(decision, TradeRecoveryDecision::Waiting(_)));
        assert!(matches!(&commands[..], [(id, AccountCommand::ReviveOnSpot)] if id == "peer"));
        peer.set_dead(true);
        assert!(tick(&mut recovery, 1_999, &anchor, Some(&peer))
            .1
            .is_empty());
        let (_, commands) = tick(&mut recovery, 2_000, &anchor, Some(&peer));
        assert!(matches!(&commands[..], [(id, AccountCommand::ReturnTown)] if id == "peer"));
        peer.map_id = 21;
        peer.trade_map_seq += 1;
        let (decision, commands) = tick(&mut recovery, 2_001, &anchor, Some(&peer));
        assert!(matches!(decision, TradeRecoveryDecision::Waiting(_)));
        assert!(commands.is_empty());
        peer.set_dead(false);
        assert_eq!(
            tick(&mut recovery, 2_002, &anchor, Some(&peer)).0,
            TradeRecoveryDecision::Ready
        );
        assert_eq!(recovery.anchor_deaths, 0);
        assert_eq!(peer.death_seq, 1);
    }

    #[test]
    fn unrecovered_death_retries_after_single_fallback_and_cooldown() {
        let mut anchor = online("anchor");
        let mut recovery = TradeRecovery::default();
        recovery.seed_anchor(&anchor);
        anchor.set_dead(true);
        tick(&mut recovery, 0, &anchor, None);
        tick(&mut recovery, 2_000, &anchor, None);
        let (decision, commands) = tick(&mut recovery, 7_000, &anchor, None);
        assert!(matches!(decision, TradeRecoveryDecision::Interrupted(_)));
        assert!(commands.is_empty());
        assert_eq!(recovery.anchor_deaths, 1);
        assert!(
            tick(&mut recovery, 7_000 + RETRY_COOLDOWN_MS - 1, &anchor, None)
                .1
                .is_empty()
        );
        let (_, commands) = tick(&mut recovery, 7_000 + RETRY_COOLDOWN_MS, &anchor, None);
        assert!(matches!(&commands[..], [(_, AccountCommand::ReviveOnSpot)]));
        assert_eq!(recovery.anchor_deaths, 1);
    }

    #[test]
    fn counts_only_deaths_in_the_rendezvous_and_uses_location_at_death_time() {
        let mut anchor = online("anchor");
        let mut recovery = TradeRecovery::default();
        recovery.seed_anchor(&anchor);
        anchor.set_dead(true);
        anchor.set_dead(false);
        anchor.zone_id = 2;
        anchor.set_dead(true);
        anchor.set_dead(false);
        anchor.zone_id = 1;
        anchor.map_name = "Nhà Gohan".into();
        anchor.set_dead(true);
        anchor.set_dead(false);
        assert!(matches!(
            tick(&mut recovery, 1, &anchor, None).0,
            TradeRecoveryDecision::Waiting(_)
        ));
        assert_eq!(recovery.anchor_deaths, 1);
    }

    fn zone(zone_id: i8, num_players: u8, max_players: u8) -> ZoneInfo {
        ZoneInfo {
            zone_id,
            pts: 0,
            num_players,
            max_players,
        }
    }

    #[test]
    fn fourth_death_fetches_fresh_zones_and_waits_for_confirmed_relocation() {
        let mut anchor = online("anchor");
        let mut recovery = TradeRecovery::default();
        recovery.seed_anchor(&anchor);
        for death in 0..4 {
            anchor.set_dead(true);
            anchor.set_dead(true);
            anchor.set_dead(false);
            // The watch channel can coalesce death and revive into one snapshot.
            assert!(matches!(
                tick(&mut recovery, death, &anchor, None).0,
                TradeRecoveryDecision::Waiting(_)
            ));
            assert_eq!(recovery.anchor_deaths, death as u8 + 1);
            assert_eq!(recovery.needs_relocation(), death == 3);
        }
        anchor.last_zone_list = Some(vec![zone(9, 0, 10)]);
        let (_, commands) = tick(&mut recovery, 4, &anchor, None);
        assert!(matches!(
            &commands[..],
            [(_, AccountCommand::RequestZoneList)]
        ));
        assert!(matches!(
            tick(&mut recovery, 5, &anchor, None).0,
            TradeRecoveryDecision::Waiting(_)
        ));
        anchor.zone_list_seq += 1;
        anchor.last_zone_list = Some(vec![
            zone(-1, 0, 10),
            zone(1, 0, 10),
            zone(2, 6, 6),
            zone(3, 5, 10),
            zone(4, 2, 10),
        ]);
        assert_eq!(
            tick(&mut recovery, 6, &anchor, None).0,
            TradeRecoveryDecision::Relocate(4)
        );
        assert_eq!(recovery.pending_zone(), Some(4));
        assert!(!recovery.confirm_zone(3));
        assert_eq!(recovery.anchor_deaths, 4);
        let persisted = serde_json::to_string(&recovery).unwrap();
        let mut restored: TradeRecovery = serde_json::from_str(&persisted).unwrap();
        assert_eq!(restored, recovery.persistent());
        assert_eq!(
            tick(&mut restored, 7, &anchor, None).0,
            TradeRecoveryDecision::Relocate(4)
        );
        assert!(restored.confirm_zone(4));
        assert!(!restored.needs_relocation());
        assert_eq!(restored.anchor_deaths, 0);
    }

    #[test]
    fn off_map_waits_for_travel_and_unavailable_zone_list_retries_are_bounded() {
        let mut anchor = online("anchor");
        let mut recovery = TradeRecovery {
            anchor_deaths: 4,
            ..TradeRecovery::default()
        };
        anchor.map_name = "Nhà Gohan".into();
        let (decision, commands) = tick(&mut recovery, 0, &anchor, None);
        assert_eq!(decision, TradeRecoveryDecision::Ready);
        assert!(commands.is_empty());
        anchor.map_name = "Làng Aru".into();
        for attempt in 0..3 {
            let (decision, commands) =
                tick(&mut recovery, attempt * ZONE_LIST_TIMEOUT_MS, &anchor, None);
            assert!(matches!(decision, TradeRecoveryDecision::Waiting(_)));
            assert!(matches!(
                &commands[..],
                [(_, AccountCommand::RequestZoneList)]
            ));
            anchor.zone_list_seq += 1;
            anchor.last_zone_list = Some(vec![zone(1, 0, 10), zone(2, 10, 10)]);
        }
        let (decision, commands) = tick(&mut recovery, 3 * ZONE_LIST_TIMEOUT_MS, &anchor, None);
        assert!(matches!(decision, TradeRecoveryDecision::Waiting(_)));
        assert!(commands.is_empty());
        let (_, commands) = tick(
            &mut recovery,
            3 * ZONE_LIST_TIMEOUT_MS + RETRY_COOLDOWN_MS - 1,
            &anchor,
            None,
        );
        assert!(commands.is_empty());
        let (_, commands) = tick(
            &mut recovery,
            3 * ZONE_LIST_TIMEOUT_MS + RETRY_COOLDOWN_MS,
            &anchor,
            None,
        );
        assert!(matches!(
            &commands[..],
            [(_, AccountCommand::RequestZoneList)]
        ));
        assert_eq!(recovery.anchor_deaths, 4);
    }
    #[test]
    fn rejecting_pending_zone_preserves_threshold_and_reselects() {
        let mut anchor = online("anchor");
        let mut recovery = TradeRecovery {
            anchor_deaths: 4,
            pending_zone: Some(2),
            ..Default::default()
        };
        assert!(!recovery.reject_zone(3));
        assert!(recovery.reject_zone(2));
        assert!(recovery.needs_relocation());
        tick(&mut recovery, 1, &anchor, None);
        anchor.zone_list_seq += 1;
        anchor.last_zone_list = Some(vec![zone(2, 0, 10), zone(3, 1, 10)]);
        assert_eq!(
            tick(&mut recovery, 2, &anchor, None).0,
            TradeRecoveryDecision::Relocate(3)
        );
        assert_eq!(recovery.anchor_deaths, 4);
    }
}
