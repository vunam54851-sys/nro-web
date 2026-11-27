//! Shared, bounded VIP Capsule travel. No auto transaction may run through it.
use crate::automation::AutoContext;
use crate::{AutoKind, AutoRunStatus, AutoTickOutput, MapDestination};
use nro_protocol::{build_capsule_select, CapsuleDestination};

const TIMEOUT_MS: u64 = 10_000;
const MAX_ATTEMPTS: u8 = 3;

#[derive(Debug)]
enum Phase {
    Idle,
    List { since: u64 },
    Arrival { since: u64 },
    Blocked(String),
}

pub(crate) struct Travel {
    pub destination: MapDestination,
    phase: Phase,
    attempts: u8,
}

impl Travel {
    pub fn new(destination: MapDestination) -> Self {
        Self {
            destination,
            phase: Phase::Idle,
            attempts: 0,
        }
    }

    pub fn active(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }
    pub fn retry_available(&self) -> bool {
        matches!(self.phase, Phase::Blocked(_))
    }

    pub fn retry(&mut self) -> bool {
        if !self.retry_available() {
            return false;
        }
        self.arrived();
        true
    }

    pub fn arrived(&mut self) {
        self.phase = Phase::Idle;
        self.attempts = 0;
    }

    pub fn disconnected(&mut self) {
        // A reply from the old socket cannot complete a new request. Preserve
        // the budget and terminal pause across repeated reconnect attempts.
        if !self.retry_available() {
            self.phase = Phase::Idle;
        }
    }

    fn output(&self, kind: AutoKind) -> AutoTickOutput {
        let target = format!(
            "{} (ID {})",
            self.destination.map_name, self.destination.map_id
        );
        let reason = match &self.phase {
            Phase::Blocked(reason) => {
                format!("{reason}; giữ tiến độ. Bấm Thử lại Capsule sau khi xử lý")
            }
            Phase::Arrival { .. } => format!("Đang bay tới {target}; lần {}/3", self.attempts),
            _ => format!(
                "Đang mở Capsule VIP 194 tới {target}; lần {}/3",
                self.attempts
            ),
        };
        AutoTickOutput {
            status: AutoRunStatus::Paused { kind, reason },
            ..Default::default()
        }
    }

    fn block(&mut self, kind: AutoKind, reason: String) -> AutoTickOutput {
        self.phase = Phase::Blocked(reason.clone());
        let mut out = self.output(kind);
        out.log = Some(reason);
        out
    }

    pub fn tick(&mut self, now: u64, kind: AutoKind, ctx: &AutoContext<'_>) -> AutoTickOutput {
        match self.phase {
            Phase::Blocked(_) => return self.output(kind),
            Phase::List { since } | Phase::Arrival { since }
                if now.saturating_sub(since) < TIMEOUT_MS =>
            {
                return self.output(kind)
            }
            _ => {}
        }
        if self.attempts >= MAX_ATTEMPTS {
            return self.block(
                kind,
                "Không đến được map đích sau 3 lần dùng Capsule (10 giây/lần)".into(),
            );
        }
        if map_key(&self.destination.map_name).is_empty() {
            return self.block(kind, "Chưa cấu hình tên map đích cho Capsule".into());
        }
        let Some(packet) = ctx.use_item(194) else {
            return self.block(kind, "Không có Capsule VIP ID 194 trong hành trang".into());
        };
        self.attempts += 1;
        self.phase = Phase::List { since: now };
        let mut out = self.output(kind);
        out.log = Some(format!(
            "Dùng Capsule VIP đến {} (ID {}), lần {}/3",
            self.destination.map_name, self.destination.map_id, self.attempts
        ));
        out.packets.push(packet);
        out
    }

    pub fn on_list(
        &mut self,
        now: u64,
        kind: AutoKind,
        maps: &[CapsuleDestination],
    ) -> AutoTickOutput {
        let Phase::List { since } = self.phase else {
            return self.output(kind);
        };
        if now.saturating_sub(since) >= TIMEOUT_MS {
            return self.output(kind);
        }
        let chosen = select_destination(maps, &self.destination.map_name).or_else(|| {
            if matches!(self.destination.map_id, 21..=23) {
                select_destination(maps, "Về nhà")
            } else {
                None
            }
        });
        match chosen {
            Some(index) => {
                self.phase = Phase::Arrival { since };
                let mut out = self.output(kind);
                if let Some(dest) = maps.get(index as usize) {
                    out.log = Some(format!(
                        "Đã chọn '{}' (#{}) trong Capsule, đang bay...",
                        dest.map_name, index
                    ));
                }
                out.packets.push(build_capsule_select(index));
                out
            }
            None => {
                let available: Vec<&str> = maps.iter().map(|m| m.map_name.as_str()).collect();
                self.block(
                    kind,
                    format!(
                        "Capsule không có đích duy nhất khớp tên map '{}' (danh sách: {:?})",
                        self.destination.map_name, available
                    ),
                )
            }
        }
    }
}

// Exact accent-insensitive names; never a substring or a fixed menu index.
pub(crate) fn map_key(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| {
            Some(match c {
                '\u{0300}'..='\u{036f}' => return None,
                'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ'
                | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
                'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => {
                    'e'
                }
                'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
                'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ'
                | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
                'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => {
                    'u'
                }
                'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
                'đ' => 'd',
                _ => c,
            })
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_zone_suffix(s: &str) -> &str {
    let s = s.trim();
    for (open, close) in [("(", ")"), ("[", "]")] {
        if let Some(body) = s.strip_suffix(close) {
            if let Some((before, inside)) = body.rsplit_once(open) {
                if let Some(num) = inside.trim().strip_prefix("khu ") {
                    if !num.trim().is_empty() && num.trim().chars().all(|c| c.is_ascii_digit()) {
                        return before.trim();
                    }
                }
            }
        }
    }
    if let Some((before, after)) = s.rsplit_once("- khu ") {
        if !after.trim().is_empty() && after.trim().chars().all(|c| c.is_ascii_digit()) {
            return before.trim();
        }
    }
    s
}

pub(crate) fn select_destination(maps: &[CapsuleDestination], target: &str) -> Option<u8> {
    let target = map_key(target);
    if target.is_empty() {
        return None;
    }
    for previous in [false, true] {
        let mut matches = maps.iter().enumerate().filter(|(_, entry)| {
            let key = map_key(&entry.map_name);
            if previous {
                key.strip_prefix("ve cho cu:")
                    .is_some_and(|name| strip_zone_suffix(name) == target)
            } else {
                key == target
            }
        });
        if let Some((index, _)) = matches.next() {
            return if matches.next().is_none() {
                u8::try_from(index).ok()
            } else {
                None
            };
        }
    }
    None
}
