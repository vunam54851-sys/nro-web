//! Lõi điều phối đa tài khoản (`tokio`), quản lý `WorldState`, bộ đếm hành trang `1581`/`459` và lưu cấu hình JSON.

pub mod config_store;
mod death_recovery;
pub mod manager;
pub mod state;
pub mod worker;

pub use config_store::{
    AccountConfig, AccountsFile, AppConfigStore, PresetConfig, PresetsFile, ServerEndpoint,
};
pub use manager::{AccountCommand, AccountManager};
pub use nro_protocol::{ITEM_ID_PHIEU_GIAM_GIA, ITEM_ID_RUONG_HONG_NGOC};
pub use state::{AccountSnapshot, BagState, ConnectionStatus, LogEntry, LogLevel};

pub mod account_transfer;
mod auto_recovery;
