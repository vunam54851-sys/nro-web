//! Quản lý tập trung nhiều `AccountWorker` chạy song song trong 1 `tokio` runtime.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use nro_autos::{AutoKind, BossSyncBus, ToolSettings};
use tokio::sync::{mpsc, watch};

use crate::config_store::{AccountConfig, AppConfigStore, ServerEndpoint};
use crate::state::AccountSnapshot;
use crate::worker::spawn_account_worker_with_data_dir_and_bus;

#[derive(Debug, Clone)]
pub enum AccountCommand {
    Connect,
    Disconnect,
    Shutdown,
    UpdateSettings {
        settings: ToolSettings,
        preset_name: Option<String>,
    },
    UpdateAccountInfo {
        new_config: AccountConfig,
        new_endpoint: ServerEndpoint,
    },
    StartAuto(AutoKind),
    StartAutoTracked { kind: AutoKind, generation: u64 },
    RestoreAutoTracked { kind: AutoKind, generation: u64 },
    RetryTravel,
    StopAuto(String),
    ScanBossList {
        vip: bool,
    },
    ResetSanBossStats,
    ResetTrichXuatStats,
    ResetFarmQuaiStats,
    ResetRongThanStats,
    RefreshSkills,
    ReviveOnSpot,
    ReturnTown,
    RequestZoneList,
    ChangeZone(i8),
    SendChat(String),
    UseItemById(i16),
    UseBagSlot(usize),
    OpenNpcMenu(i16),
    ConfirmNpcMenu {
        npc_id: i16,
        option: usize,
        revision: u64,
    },
    SubmitClientInput {
        values: Vec<String>,
        revision: u64,
    },
    SendTrade {
        action: i8,
        player_id: i32,
        index: i8,
        num: i32,
    },
    MoveTo {
        x: i16,
        y: i16,
    },
    SelectCapsule(u8),
    ChangeMap {
        is_offline: bool,
    },
    BuyShopItem {
        buy_type: i8,
        item_id: i16,
        quantity: i16,
    },
}

struct WorkerHandle {
    task: tokio::task::JoinHandle<()>,
    cmd_tx: mpsc::UnboundedSender<AccountCommand>,
    state_rx: watch::Receiver<AccountSnapshot>,
}

pub struct AccountManager {
    workers: BTreeMap<String, WorkerHandle>,
    data_dir: Option<PathBuf>,
    boss_sync_bus: Arc<BossSyncBus>,
}

impl AccountManager {
    pub fn from_store(store: &AppConfigStore) -> Self {
        Self::from_store_opt(store, None)
    }

    pub fn from_store_with_data_dir(store: &AppConfigStore, data_dir: PathBuf) -> Self {
        Self::from_store_opt(store, Some(data_dir))
    }

    fn from_store_opt(store: &AppConfigStore, data_dir: Option<PathBuf>) -> Self {
        let mut mgr = Self {
            workers: BTreeMap::new(),
            data_dir,
            boss_sync_bus: Arc::new(BossSyncBus::new()),
        };
        for acc in &store.accounts_file.accounts {
            mgr.add_account(acc.clone(), store);
        }
        mgr
    }

    pub fn add_account(&mut self, acc: AccountConfig, store: &AppConfigStore) {
        let endpoint = store.resolve_server(&acc.server).unwrap_or(ServerEndpoint {
            host: "103.74.103.235".to_string(),
            port: 14445,
        });
        let settings = store.effective_settings(&acc);
        let initial_snap = AccountSnapshot::new(
            acc.id.clone(),
            acc.server.clone(),
            acc.username.clone(),
            acc.preset.clone(),
            settings.clone(),
        );
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(initial_snap);

        let task = spawn_account_worker_with_data_dir_and_bus(
            acc.clone(),
            endpoint,
            settings,
            cmd_rx,
            state_tx,
            self.data_dir.clone(),
            self.boss_sync_bus.clone(),
        );

        self.remove_account(&acc.id);
        self.workers.insert(
            acc.id,
            WorkerHandle {
                task,
                cmd_tx,
                state_rx,
            },
        );
    }

    pub fn remove_account(&mut self, account_id: &str) {
        if let Some(handle) = self.workers.remove(account_id) {
            let _ = handle.cmd_tx.send(AccountCommand::Shutdown);
            handle.task.abort();
        }
    }

    pub fn send(&self, account_id: &str, cmd: AccountCommand) {
        if let Some(handle) = self.workers.get(account_id) {
            let _ = handle.cmd_tx.send(cmd);
        }
    }

    pub fn broadcast(&self, ids: &[String], cmd: AccountCommand) {
        for id in ids {
            self.send(id, cmd.clone());
        }
    }

    pub fn snapshots(&self) -> Vec<AccountSnapshot> {
        self.workers
            .values()
            .map(|h| h.state_rx.borrow().clone())
            .collect()
    }

    pub fn snapshot(&self, account_id: &str) -> Option<AccountSnapshot> {
        self.workers
            .get(account_id)
            .map(|h| h.state_rx.borrow().clone())
    }

    pub fn with_snapshot<R>(
        &self,
        account_id: &str,
        f: impl FnOnce(&AccountSnapshot) -> R,
    ) -> Option<R> {
        self.workers
            .get(account_id)
            .map(|h| f(&h.state_rx.borrow()))
    }

    #[cfg(test)]
    pub(crate) fn insert_mock_account(
        &mut self,
        snap: AccountSnapshot,
    ) -> (
        watch::Sender<AccountSnapshot>,
        mpsc::UnboundedReceiver<AccountCommand>,
    ) {
        let id = snap.account_id.clone();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(snap);
        let task = tokio::spawn(std::future::pending::<()>());
        self.remove_account(&id);
        self.workers.insert(
            id,
            WorkerHandle {
                task,
                cmd_tx,
                state_rx,
            },
        );
        (state_tx, cmd_rx)
    }
}

impl Drop for AccountManager {
    fn drop(&mut self) {
        for handle in self.workers.values() {
            handle.task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn store_with_account(auto_connect: bool, port: u16) -> AppConfigStore {
        let mut store = AppConfigStore {
            config_dir: PathBuf::from("unused-test-path"),
            presets_file: Default::default(),
            accounts_file: Default::default(),
        };
        store.accounts_file.servers.insert(
            "mock".into(),
            ServerEndpoint {
                host: "127.0.0.1".into(),
                port,
            },
        );
        store.accounts_file.accounts.push(AccountConfig {
            id: "test".into(),
            server: "mock".into(),
            username: "test".into(),
            password: "test_only".into(),
            preset: "default_farm".into(),
            auto_connect,
            overrides: None,
        });
        store
    }

    #[tokio::test]
    async fn removing_offline_worker_aborts_it_and_is_idempotent() {
        let store = store_with_account(false, 1);
        let mut manager = AccountManager::from_store(&store);
        tokio::task::yield_now().await;
        let task = manager.workers["test"].task.abort_handle();
        manager.remove_account("test");
        manager.remove_account("test");
        tokio::task::yield_now().await;
        assert!(task.is_finished());
        assert!(manager.snapshots().is_empty());
    }

    #[tokio::test]
    async fn removing_partial_login_closes_socket_and_worker() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let store = store_with_account(true, listener.local_addr().unwrap().port());
        let mut manager = AccountManager::from_store(&store);
        let (mut server, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut header = [0; 3];
        server.read_exact(&mut header).await.unwrap();
        server.write_all(&[229, 0]).await.unwrap();
        let task = manager.workers["test"].task.abort_handle();
        manager.remove_account("test");
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), server.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        assert!(task.is_finished());
        assert!(manager.snapshot("test").is_none());
    }

    #[tokio::test]
    async fn shutdown_command_exits_offline_worker() {
        let store = store_with_account(false, 1);
        let mut manager = AccountManager::from_store(&store);
        let handle = manager.workers.remove("test").unwrap();
        handle.cmd_tx.send(AccountCommand::Shutdown).unwrap();
        tokio::time::timeout(Duration::from_secs(1), handle.task)
            .await
            .unwrap()
            .unwrap();
    }
}
