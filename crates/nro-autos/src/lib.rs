//! Cấu hình tập trung (`ToolSettings`) và máy trạng thái của từng module Auto.

pub mod automation;
pub mod boss_sync;
pub mod buy_many;
pub mod config;
pub mod dung_nhanh;
pub mod farm_quai;
pub mod gop;
pub mod npc_exchange;
pub mod rong_than;
pub mod san_boss;
pub mod trich_xuat;
pub mod xmap;
mod travel;

#[cfg(test)]
mod san_boss_tests;
#[cfg(test)]
mod travel_tests;
#[cfg(test)]
mod trich_xuat_tests;
#[cfg(test)]
mod rong_than_tests;

pub use automation::{AutoContext, AutoEvent, AutoRunner};
pub use boss_sync::{BossSyncBus, BossSyncEntry};
pub use config::*;
pub use dung_nhanh::{AutoDungNhanhRunner, AutoTickOutput};

#[cfg(test)]
mod automation_tests;

#[cfg(test)]
mod reconnect_tests;

#[cfg(test)]
mod speed_tests;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AutoKind {
    #[default]
    None,
    AutoDungNhanh,
    AutoGop,
    AutoMuaNhieu,
    AutoGiaoDich,
    AutoPhaLe,
    AutoPhaLeVip,
    AutoPhanRa,
    AutoDoKiep,
    AutoSanBoss,
    AutoSanQuaNoel,
    AutoSanVanKhi,
    AutoTrichXuat,
    AutoFarmQuai,
    AutoRongThan,
    AutoDoanhTrai,
    NpcMenuHelper,
}

impl AutoKind {
    pub fn display_name(self) -> &'static str {
        match self {
            AutoKind::None => "Không chạy",
            AutoKind::AutoDungNhanh => "Auto Dùng Nhanh",
            AutoKind::AutoGop => "Auto Gộp (5 Tab)",
            AutoKind::AutoMuaNhieu => "Auto Mua Nhiều",
            AutoKind::AutoGiaoDich => "Auto Giao Dịch",
            AutoKind::AutoPhaLe => "Auto Bà Hạt Mít (2 Tab)",
            AutoKind::AutoPhaLeVip => "Auto Pha Lê VIP",
            AutoKind::AutoPhanRa => "Auto Phân Rã",
            AutoKind::AutoDoKiep => "Auto Độ Kiếp",
            AutoKind::AutoSanBoss => "Auto Săn Boss",
            AutoKind::AutoSanQuaNoel => "Auto Săn Quà Noel",
            AutoKind::AutoSanVanKhi => "Auto Săn Vận Khí",
            AutoKind::AutoTrichXuat => "Auto Trích Xuất TT",
            AutoKind::AutoFarmQuai => "Auto Farm Quái",
            AutoKind::AutoRongThan => "Auto Gọi Rồng Thần",
            AutoKind::AutoDoanhTrai => "Auto Doanh Trại",
            AutoKind::NpcMenuHelper => "NPC Menu Helper (2 Tab)",
        }
    }

    pub fn is_boss_hunt(self) -> bool {
        matches!(
            self,
            AutoKind::AutoSanBoss | AutoKind::AutoSanQuaNoel | AutoKind::AutoSanVanKhi
        )
    }

    pub const ALL: &'static [AutoKind] = &[
        AutoKind::AutoDungNhanh,
        AutoKind::AutoGop,
        AutoKind::AutoMuaNhieu,
        AutoKind::AutoGiaoDich,
        AutoKind::AutoPhaLe,
        AutoKind::AutoPhaLeVip,
        AutoKind::AutoPhanRa,
        AutoKind::AutoDoKiep,
        AutoKind::AutoSanBoss,
        AutoKind::AutoSanQuaNoel,
        AutoKind::AutoSanVanKhi,
        AutoKind::AutoTrichXuat,
        AutoKind::AutoFarmQuai,
        AutoKind::AutoRongThan,
        AutoKind::AutoDoanhTrai,
        AutoKind::NpcMenuHelper,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AutoRunStatus {
    #[default]
    Idle,
    Running {
        kind: AutoKind,
        step: String,
        progress: String,
    },
    Paused {
        kind: AutoKind,
        reason: String,
    },
    Stopped {
        kind: AutoKind,
        reason: String,
    },
    Alert {
        message: String,
    },
}

impl AutoRunStatus {
    pub fn short_label(&self) -> String {
        match self {
            AutoRunStatus::Idle => "Rảnh".to_string(),
            AutoRunStatus::Running {
                kind,
                step,
                progress,
            } => {
                if progress.is_empty() {
                    format!("{} • {}", kind.display_name(), step)
                } else {
                    format!("{} • {} ({})", kind.display_name(), step, progress)
                }
            }
            AutoRunStatus::Paused { kind, reason } => {
                format!("Tạm dừng {}: {}", kind.display_name(), reason)
            }
            AutoRunStatus::Stopped { kind, reason } => {
                format!("Đã dừng {}: {}", kind.display_name(), reason)
            }
            AutoRunStatus::Alert { message } => format!("Cảnh báo: {message}"),
        }
    }
}

mod coupon_refill;
mod discard;

#[cfg(test)]
mod maintenance_tests;
