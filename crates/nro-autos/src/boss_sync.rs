//! Kênh đồng bộ tọa độ Boss giữa nhiều tài khoản (Trinh sát / Săn chính / Đồng đội).
//! Đối chiếu `DecompiledSource/BossSyncBus.cs` — chạy trong RAM trên server NroWeb,
//! an toàn đa luồng qua `Mutex` (không dùng socket hay file tạm).

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BossSyncEntry {
    pub boss_key: String,
    pub boss_name: String,
    pub map_id: u8,
    pub zone_id: i8,
    pub hp: i64,
    pub alive: bool,
    pub updated_at_ms: u64,
    pub reporter_char_id: i32,
}

#[derive(Debug, Default)]
pub struct BossSyncBus {
    entries: Mutex<HashMap<(i32, String), BossSyncEntry>>,
}

impl BossSyncBus {
    pub fn new() -> Self {
        Self::default()
    }

    fn normalize_key(group_id: i32, boss_key: &str) -> Option<(i32, String)> {
        let key = boss_key.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        Some((group_id.clamp(1, 9), key))
    }

    #[allow(clippy::too_many_arguments)]
    fn write_entry(
        &self,
        group_id: i32,
        boss_key: &str,
        boss_name: &str,
        map_id: u8,
        zone_id: i8,
        hp: i64,
        alive: bool,
        now_ms: u64,
        reporter_char_id: i32,
    ) {
        let Some(k) = Self::normalize_key(group_id, boss_key) else {
            return;
        };
        let entry = BossSyncEntry {
            boss_key: k.1.clone(),
            boss_name: boss_name.to_string(),
            map_id,
            zone_id,
            hp,
            alive,
            updated_at_ms: now_ms,
            reporter_char_id,
        };
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(k, entry);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish_alive(
        &self,
        group_id: i32,
        boss_key: &str,
        boss_name: &str,
        map_id: u8,
        zone_id: i8,
        hp: i64,
        now_ms: u64,
        reporter_char_id: i32,
    ) {
        self.write_entry(
            group_id,
            boss_key,
            boss_name,
            map_id,
            zone_id,
            hp,
            true,
            now_ms,
            reporter_char_id,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish_dead(
        &self,
        group_id: i32,
        boss_key: &str,
        boss_name: &str,
        map_id: u8,
        zone_id: i8,
        now_ms: u64,
        reporter_char_id: i32,
    ) {
        self.write_entry(
            group_id,
            boss_key,
            boss_name,
            map_id,
            zone_id,
            0,
            false,
            now_ms,
            reporter_char_id,
        );
    }

    pub fn find_entry(
        &self,
        group_id: i32,
        boss_key: &str,
        now_ms: u64,
        alive_ttl_ms: u64,
        dead_ttl_ms: u64,
    ) -> Option<BossSyncEntry> {
        let k = Self::normalize_key(group_id, boss_key)?;
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get(&k)?;
        if entry.updated_at_ms > now_ms.saturating_add(5_000) {
            return None;
        }
        let age = now_ms.saturating_sub(entry.updated_at_ms);
        let ttl = if entry.alive {
            alive_ttl_ms
        } else {
            dead_ttl_ms
        };
        if age <= ttl {
            Some(entry.clone())
        } else {
            None
        }
    }

    pub fn clear_group(&self, group_id: i32) {
        let gid = group_id.clamp(1, 9);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|(g, _), _| *g != gid);
    }

    /// Trích số giây chờ đổi khu từ thông báo server (ví dụ `"Vui lòng đợi 8 giây"` -> `8150ms`).
    pub fn parse_zone_cooldown_ms(text: &str, fallback_ms: u64) -> u64 {
        let lower = text.to_lowercase();
        let idx = lower.find("giây").or_else(|| lower.find("giay"));
        let Some(pos) = idx else {
            return fallback_ms;
        };
        let prefix = lower[..pos].trim_end();
        let digits: String = prefix
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if digits.is_empty() || digits.len() > 4 {
            return fallback_ms;
        }
        match digits.parse::<u64>() {
            Ok(sec) if (1..=120).contains(&sec) => sec * 1000 + 150,
            _ => fallback_ms,
        }
    }
}
