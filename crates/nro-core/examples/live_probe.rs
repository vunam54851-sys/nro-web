//! Read-only smoke probe. Supply NRO_TEST_USER / NRO_TEST_PASSWORD in the process
//! environment; never read or write the user's saved account configuration.
use nro_core::*;
use std::{path::PathBuf, time::Duration};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let username = std::env::var("NRO_TEST_USER").map_err(|_| "Missing NRO_TEST_USER")?;
    let password = std::env::var("NRO_TEST_PASSWORD").map_err(|_| "Missing NRO_TEST_PASSWORD")?;
    let server = std::env::var("NRO_TEST_SERVER").unwrap_or_else(|_| "PROJ1".into());
    let mut store = AppConfigStore {
        config_dir: PathBuf::from("unused-live-probe"),
        presets_file: PresetsFile::default(),
        accounts_file: AccountsFile::default(),
    };
    let mut settings = nro_autos::ToolSettings::default();
    settings.auto_reconnect = false;
    settings.npc_menu_helper.is_spy_enabled = true;
    store.accounts_file.accounts.push(AccountConfig {
        id: "live_probe".into(),
        server,
        username,
        password,
        preset: "default_farm".into(),
        auto_connect: true,
        overrides: Some(settings),
    });
    let mut manager = AccountManager::from_store(&store);
    let result = tokio::time::timeout(Duration::from_secs(40), async {
        let snap = loop {
            let snap = manager.snapshot("live_probe").ok_or("Missing worker")?;
            if snap.connection.is_online() && snap.char_id != 0 && !snap.map_name.is_empty() {
                break snap;
            }
            if let ConnectionStatus::Error(reason) = &snap.connection {
                return Err(format!("Login rejected: {reason}"));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        println!(
            "ONLINE map={} zone={} npcs={} bag_slots={} HN={} GG={}",
            snap.map_id,
            snap.zone_id,
            snap.npcs.len(),
            snap.bag.total_slots(),
            snap.bag.ruong_hong_ngoc_count(),
            snap.bag.phieu_giam_gia_count()
        );
        println!(
            "NPC_POSITIONS={:?}",
            snap.npcs
                .iter()
                .map(|npc| (npc.template_id, npc.x, npc.y))
                .collect::<Vec<_>>()
        );
        if std::env::args().any(|a| a == "--menus") {
            let mut failures = vec![];
            let selected = std::env::var("NRO_TEST_NPC")
                .ok()
                .and_then(|s| s.parse::<i8>().ok());
            for npc in snap.npcs.iter().filter(|n| {
                selected.map_or([92, 56, 66, 18].contains(&n.template_id), |id| {
                    n.template_id == id
                })
            }) {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                manager.send(
                    "live_probe",
                    AccountCommand::OpenNpcMenu(i16::from(npc.template_id)),
                );
                let menu = tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        let next = manager.snapshot("live_probe").unwrap();
                        if let Some(menu) = next
                            .npc_menu
                            .filter(|m| m.npc_id == i16::from(npc.template_id))
                        {
                            break menu;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                })
                .await;
                let menu = match menu {
                    Ok(menu) => menu,
                    Err(_) => {
                        manager.send(
                            "live_probe",
                            AccountCommand::OpenNpcMenu(i16::from(npc.template_id)),
                        );
                        let retried = tokio::time::timeout(Duration::from_secs(5), async {
                            loop {
                                if let Some(menu) = manager
                                    .snapshot("live_probe")
                                    .unwrap()
                                    .npc_menu
                                    .filter(|m| m.npc_id == i16::from(npc.template_id))
                                {
                                    break menu;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        })
                        .await;
                        match retried {
                            Ok(menu) => menu,
                            Err(_) => {
                                failures.push(npc.template_id);
                                eprintln!("MENU_TIMEOUT npc={}", npc.template_id);
                                continue;
                            }
                        }
                    }
                };
                println!("MENU npc={} options={:?}", menu.npc_id, menu.options);
                if std::env::args().any(|a| a == "--shops") {
                    if let Some(option) = menu.options.iter().position(|s| {
                        let s = s
                            .to_lowercase()
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ");
                        s.contains("cửa hàng") || s.contains("shop")
                    }) {
                        let revision = manager.snapshot("live_probe").unwrap().interaction_revision;
                        manager.send(
                            "live_probe",
                            AccountCommand::ConfirmNpcMenu {
                                npc_id: menu.npc_id,
                                option,
                                revision,
                            },
                        );
                        if let Ok(shop) = tokio::time::timeout(Duration::from_secs(5), async {
                            loop {
                                if let Some(shop) = manager.snapshot("live_probe").unwrap().shop {
                                    break shop;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        })
                        .await
                        {
                            println!(
                                "SHOP npc={} type={} item_ids={:?}",
                                menu.npc_id,
                                shop.shop_type,
                                shop.tabs
                                    .iter()
                                    .flat_map(|t| t.items.iter().flatten())
                                    .map(|i| i.template_id)
                                    .collect::<Vec<_>>()
                            );
                        } else {
                            eprintln!("SHOP_TIMEOUT npc={}", menu.npc_id);
                            failures.push(npc.template_id);
                        }
                    }
                }
                // Only root shop choices are permitted; never send buyItem,
                // quantity submissions, exchanges or useItem.
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if !failures.is_empty() {
                return Err(format!("Menus/shops unavailable for NPCs {failures:?}"));
            }
        }
        Ok::<(), String>(())
    })
    .await;
    if !matches!(&result, Ok(Ok(()))) {
        if let Some(snap) = manager.snapshot("live_probe") {
            eprintln!(
                "PROBE_STATE connection={} char_id={} map={} npcs={}",
                snap.connection.label(),
                snap.char_id,
                snap.map_id,
                snap.npcs.len()
            );
            let account = &store.accounts_file.accounts[0];
            for log in snap.logs.iter().rev().take(16).rev() {
                let safe = log
                    .message
                    .replace(&account.username, "[account]")
                    .replace(&account.password, "[secret]");
                eprintln!("PROBE_LOG {safe}");
            }
        }
    }
    manager.remove_account("live_probe");
    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err("Live probe timed out".into()),
    }
}
