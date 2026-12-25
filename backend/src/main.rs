mod api;
mod auth;
mod bootstrap;
mod store;
#[cfg(feature = "supabase")]
mod supabase;

use std::{io::Read, path::PathBuf};

fn paths() -> (PathBuf, PathBuf) {
    (
        std::env::var_os("NRO_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "data".into()),
        std::env::var_os("NRO_KEY_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| "secrets/vault.key".into()),
    )
}

fn configured_worker_threads() -> usize {
    std::env::var("NRO_WORKER_THREADS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.clamp(1, 16))
        .unwrap_or(2)
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(configured_worker_threads())
        .build()
        .unwrap_or_else(|error| {
            eprintln!("NroWeb: Không khởi tạo được runtime: {error}");
            std::process::exit(1);
        });
    if let Err(error) = runtime.block_on(run()) {
        eprintln!("NroWeb: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (data, key) = paths();
    if args.first().is_some_and(|arg| arg == "setup") {
        let username = args
            .windows(2)
            .find(|pair| pair[0] == "--username")
            .map(|pair| pair[1].clone())
            .unwrap_or_else(|| "admin".into());
        auth::validate_username(&username)?;
        let password = if args.iter().any(|arg| arg == "--password-stdin") {
            let mut value = String::new();
            std::io::stdin()
                .read_to_string(&mut value)
                .map_err(|_| "Không đọc được mật khẩu từ stdin")?;
            value.trim_end_matches(['\r', '\n']).to_string()
        } else {
            let first = rpassword::prompt_password("Mật khẩu dashboard (ít nhất 12 ký tự): ")
                .map_err(|_| "Không đọc được mật khẩu")?;
            let second = rpassword::prompt_password("Nhập lại mật khẩu: ")
                .map_err(|_| "Không đọc được mật khẩu")?;
            if first != second {
                return Err("Hai mật khẩu không khớp".into());
            }
            first
        };
        let password_hash = auth::password_hash(&password)?;
        store::Vault::initialize(
            &data,
            &key,
            store::Owner {
                username,
                password_hash,
            },
        )?;
        println!("Đã thiết lập dashboard. Chạy nro-web để mở máy chủ.");
        return Ok(());
    }
    if args.first().is_some_and(|arg| arg == "healthcheck") {
        let port = std::env::var("NRO_BIND")
            .ok()
            .and_then(|v| v.parse::<std::net::SocketAddr>().ok())
            .map(|v| v.port().to_string())
            .unwrap_or_else(|| std::env::var("PORT").unwrap_or_else(|_| "8080".into()));
        let address = format!("127.0.0.1:{port}");
        let mut stream = std::net::TcpStream::connect_timeout(
            &address.parse().map_err(|_| "PORT không hợp lệ")?,
            std::time::Duration::from_secs(2),
        )
        .map_err(|_| "Máy chủ chưa sẵn sàng")?;
        use std::io::Write;
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .map_err(|_| "Lỗi healthcheck")?;
        stream
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .map_err(|_| "Lỗi healthcheck")?;
        let mut result = String::new();
        stream
            .read_to_string(&mut result)
            .map_err(|_| "Lỗi healthcheck")?;
        return if result.starts_with("HTTP/1.1 200") {
            Ok(())
        } else {
            Err("Máy chủ chưa sẵn sàng".into())
        };
    }
    if args.first().is_some_and(|arg| arg == "keygen") {
        use aes_gcm::{
            aead::{KeyInit, OsRng},
            Aes256Gcm,
        };
        let key: [u8; 32] = Aes256Gcm::generate_key(OsRng).into();
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        println!("NRO_KEY_HEX={hex}");
        return Ok(());
    }
    if !args.is_empty() {
        return Err("Cú pháp: nro-web [setup --username admin | healthcheck | keygen]".into());
    }
    let bind = std::env::var("NRO_BIND").unwrap_or_else(|_| match std::env::var("PORT") {
        Ok(port) => format!("0.0.0.0:{port}"),
        Err(_) => "127.0.0.1:8080".into(),
    });
    let address: std::net::SocketAddr = bind.parse().map_err(|_| "NRO_BIND/PORT không hợp lệ")?;
    let default_url = format!("http://127.0.0.1:{}", address.port());
    let public_url = std::env::var("NRO_PUBLIC_URL").unwrap_or(default_url);
    let extra = std::env::var("NRO_ALLOWED_ORIGINS").unwrap_or_default();
    let config = api::WebConfig::new(&public_url, &extra)?;
    #[cfg(feature = "supabase")]
    let (vault, stored, report) =
        if let Some(sb_config) = supabase::config_from_env(bootstrap::read_env)? {
            let master_key = supabase::key_from_env(bootstrap::read_env)?.ok_or(
                "Khi dùng Supabase, cần đặt NRO_KEY_HEX (64 ký tự hex) hoặc NRO_KEY_BASE64 (32 byte). Chạy 'nro-web keygen' để tạo khóa mới.",
            )?;
            store::Vault::bootstrap_supabase(data, sb_config, master_key, || {
                bootstrap::owner_from_env(bootstrap::read_env)
            })
            .await?
        } else {
            store::Vault::bootstrap(&data, &key, || {
                bootstrap::owner_from_env(bootstrap::read_env)
            })?
        };
    #[cfg(not(feature = "supabase"))]
    let (vault, stored, report) = {
        if bootstrap::read_env("SUPABASE_URL")?.is_some_and(|v| !v.trim().is_empty())
            || bootstrap::read_env("SUPABASE_SERVICE_ROLE_KEY")?.is_some_and(|v| !v.trim().is_empty())
        {
            return Err("Bản build này tắt tính năng Supabase (--no-default-features)".into());
        }
        store::Vault::bootstrap(&data, &key, || {
            bootstrap::owner_from_env(bootstrap::read_env)
        })?
    };
    if let Some(desc) = vault.supabase_description() {
        println!("storage: supabase ({desc})");
    }
    println!(
        "bootstrap: key {}",
        if report.key_created {
            "created"
        } else {
            "loaded"
        }
    );
    println!(
        "bootstrap: {}",
        if report.admin_created {
            "admin created"
        } else {
            "skipped (already initialized)"
        }
    );
    let state = api::AppState::new(vault, stored, config);
    if state.vault.supabase_description().is_some() {
        let keepalive_vault = std::sync::Arc::clone(&state.vault);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(12 * 60 * 60));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await;
            loop {
                interval.tick().await;
                if let Err(err) = keepalive_vault.touch_supabase().await {
                    eprintln!("Supabase keep-alive warning: {err}");
                }
            }
        });
    }
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|_| "Không mở được cổng HTTP")?;
    println!(
        "listening: {}",
        listener
            .local_addr()
            .map_err(|_| "Không đọc được địa chỉ HTTP")?
    );
    println!("NRO Web đang chạy tại {public_url}. Đóng trình duyệt không dừng Auto.");
    axum::serve(listener, api::router(state))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|_| "Máy chủ HTTP đã dừng do lỗi".to_string())
}

async fn shutdown() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        let terminate = async {
            if let Ok(mut signal) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                signal.recv().await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! { _ = interrupt => {}, _ = terminate => {} }
    }
    #[cfg(not(unix))]
    interrupt.await;
}
