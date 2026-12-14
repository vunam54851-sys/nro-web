//! Lưu trữ bền vững thống kê & lịch sử gọi Rồng Thần theo từng tài khoản.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Local;
use nro_autos::{DragonWishCompleted, RongThanHistoryEntry, RongThanTelemetry};

const MAX_RECENT_HISTORY: usize = 50;

#[derive(Debug, Clone, Default)]
pub struct RongThanStore {
    dir: Option<PathBuf>,
}

impl RongThanStore {
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self {
            dir: data_dir.map(|d| d.join("rong_than")),
        }
    }

    fn safe_id(account_id: &str) -> String {
        let s: String = account_id
            .chars()
            .take(80)
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if s.is_empty() {
            "unknown".to_string()
        } else {
            s
        }
    }

    fn stats_path(dir: &Path, account_id: &str) -> PathBuf {
        dir.join(format!("stats_{}.json", Self::safe_id(account_id)))
    }

    fn history_log_path(dir: &Path) -> PathBuf {
        dir.join("rong_than_history.log")
    }

    pub fn load(&self, account_id: &str) -> RongThanTelemetry {
        let Some(dir) = &self.dir else {
            return RongThanTelemetry::default();
        };
        let path = Self::stats_path(dir, account_id);
        let Ok(raw) = fs::read_to_string(&path) else {
            return RongThanTelemetry::default();
        };
        let mut stats: RongThanTelemetry = serde_json::from_str(&raw).unwrap_or_default();
        stats.cooldown_remaining_secs = None;
        stats.login_in_secs = None;
        stats.state_label.clear();
        stats
    }

    fn save_stats(&self, account_id: &str, stats: &RongThanTelemetry) {
        let Some(dir) = &self.dir else {
            return;
        };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        let path = Self::stats_path(dir, account_id);
        let tmp = dir.join(format!(
            "stats_{}.{}.tmp",
            Self::safe_id(account_id),
            std::process::id()
        ));
        let mut persisted = stats.clone();
        persisted.cooldown_remaining_secs = None;
        persisted.login_in_secs = None;
        persisted.state_label.clear();
        let Ok(json) = serde_json::to_vec_pretty(&persisted) else {
            return;
        };
        if fs::write(&tmp, &json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }

    pub fn record_success(
        &self,
        account_id: &str,
        char_name: &str,
        server: &str,
        completed: &DragonWishCompleted,
        current: &RongThanTelemetry,
    ) -> RongThanTelemetry {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut next = current.clone();
        next.success_count = completed.success_count.max(next.success_count);
        next.last_wish_at = now.clone();
        next.last_wish_name = completed.wish_label.clone();
        next.last_map_name = format!("{} (K{})", completed.map_name, completed.zone_id);
        next.recent_history.insert(
            0,
            RongThanHistoryEntry {
                timestamp: now.clone(),
                wish_label: completed.wish_label.clone(),
                map_name: completed.map_name.clone(),
                zone_id: completed.zone_id,
            },
        );
        next.recent_history.truncate(MAX_RECENT_HISTORY);

        self.save_stats(account_id, &next);

        if let Some(dir) = &self.dir {
            if fs::create_dir_all(dir).is_ok() {
                if let Ok(mut file) = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(Self::history_log_path(dir))
                {
                    let char_label = if char_name.trim().is_empty() {
                        account_id
                    } else {
                        char_name
                    };
                    let _ = writeln!(
                        file,
                        "[{now}] acc={account_id} char={char_label} server={server} map={} K{} wish=\"{}\" total={}",
                        completed.map_name,
                        completed.zone_id,
                        completed.wish_label,
                        next.success_count
                    );
                }
            }
        }
        next
    }

    pub fn reset(&self, account_id: &str) -> RongThanTelemetry {
        let next = RongThanTelemetry::default();
        self.save_stats(account_id, &next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_persists_records_and_resets() {
        let base = std::env::temp_dir().join(format!(
            "nro_rong_than_store_test_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let store = RongThanStore::new(Some(base.clone()));
        let initial = store.load("acc_01");
        assert_eq!(initial.success_count, 0);

        let completed = DragonWishCompleted {
            wish_label: "+20 Khí Vận".into(),
            map_id: 7,
            map_name: "Làng Mori".into(),
            zone_id: 4,
            success_count: 1,
        };
        let updated = store.record_success("acc_01", "Whis", "S1", &completed, &initial);
        assert_eq!(updated.success_count, 1);
        assert_eq!(updated.recent_history.len(), 1);

        let reloaded = store.load("acc_01");
        assert_eq!(reloaded.success_count, 1);
        assert_eq!(reloaded.last_wish_name, "+20 Khí Vận");
        assert_eq!(reloaded.recent_history.len(), 1);

        let log_content = fs::read_to_string(base.join("rong_than/rong_than_history.log")).unwrap();
        assert!(log_content.contains("acc=acc_01"));
        assert!(log_content.contains("wish=\"+20 Khí Vận\""));

        let reset = store.reset("acc_01");
        assert_eq!(reset.success_count, 0);
        assert_eq!(store.load("acc_01").success_count, 0);

        let _ = fs::remove_dir_all(&base);
    }
}
