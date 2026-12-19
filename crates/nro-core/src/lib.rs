//! Lõi điều phối đa tài khoản (`tokio`), quản lý `WorldState`, bộ đếm hành trang `1581`/`459` và lưu cấu hình JSON.

pub mod acc_bootstrap;
pub mod config_store;
mod death_recovery;
pub mod manager;
pub mod state;
pub mod trade_coordinator;
mod trade_recovery;
pub mod worker;

pub use acc_bootstrap::{
    house_exit_route, village_shop_npc, AccBootstrapConfig, AccBootstrapCoordinator,
    AccBootstrapSnapshot, BootstrapAccountRow, BootstrapStep,
};
pub use config_store::{
    AccountConfig, AccountsFile, AppConfigStore, PresetConfig, PresetsFile, ServerEndpoint,
};
pub use manager::{AccountCommand, AccountManager};
pub use nro_protocol::{ITEM_ID_PHIEU_GIAM_GIA, ITEM_ID_RUONG_HONG_NGOC};
pub use state::{restart_policy, AccountSnapshot, AutoRestartPolicy, BagState, ConnectionStatus, LogEntry, LogLevel};
pub use trade_coordinator::{
    build_bundled_trade_turns, compute_trade_turns, DistributeTradeConfig, TradeCoordinator,
    TradeCoordinatorSnapshot, TradeDirection, TradeItemQty, TradeItemRule, TradeQueueConfig,
    TradeCheckpoint, TradeQueueRow, TradeReceiverRow,
};

pub mod account_transfer;
mod auto_recovery;
pub mod rong_than_store;
