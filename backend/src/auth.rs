use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use axum::http::HeaderMap;
use rand::{rngs::OsRng, RngCore};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const COOKIE: &str = "nro_session";
const TTL: Duration = Duration::from_secs(12 * 60 * 60);

pub fn validate_username(username: &str) -> Result<(), String> {
    if username.len() < 3
        || username.len() > 64
        || !username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
    {
        return Err("Tên đăng nhập cần 3–64 ký tự chữ, số, dấu chấm/gạch".into());
    }
    Ok(())
}

pub fn token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn password_hash(password: &str) -> Result<String, String> {
    if !(12..=256).contains(&password.len()) {
        return Err("Mật khẩu dashboard cần từ 12 đến 256 ký tự".into());
    }
    let salt = SaltString::generate(&mut OsRng);
    let params = Params::new(4096, 2, 1, None)
        .map_err(|_| "Không thể thiết lập cấu hình bảo mật".to_string())?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| "Không thể thiết lập đăng nhập".into())
}

pub fn verify(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).ok().is_some_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

pub fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("cookie")?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == COOKIE && value.len() == 64).then_some(value)
        })
}

#[derive(Clone)]
pub struct Session {
    pub csrf: String,
    pub expires: Instant,
}

pub struct Auth {
    pub sessions: HashMap<String, Session>,
    tickets: HashMap<String, (String, Instant)>,
    attempts: u32,
    window: Instant,
}

impl Auth {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            tickets: HashMap::new(),
            attempts: 0,
            window: Instant::now(),
        }
    }
    pub fn allow_login(&mut self) -> bool {
        if self.window.elapsed() >= Duration::from_secs(60) {
            self.window = Instant::now();
            self.attempts = 0;
        }
        if self.attempts >= 8 {
            return false;
        }
        self.attempts += 1;
        true
    }
    pub fn create(&mut self) -> (String, String) {
        self.sessions
            .retain(|_, session| session.expires > Instant::now());
        if self.sessions.len() >= 16 {
            self.sessions.clear();
        }
        let id = token();
        let csrf = token();
        self.sessions.insert(
            id.clone(),
            Session {
                csrf: csrf.clone(),
                expires: Instant::now() + TTL,
            },
        );
        (id, csrf)
    }
    pub fn get(&self, id: &str) -> Option<&Session> {
        self.sessions
            .get(id)
            .filter(|session| session.expires > Instant::now())
    }
    pub fn ticket(&mut self, session: &str) -> Option<String> {
        self.get(session)?;
        self.tickets
            .retain(|_, (_, expires)| *expires > Instant::now());
        if self.tickets.len() >= 64 {
            self.tickets.clear();
        }
        let ticket = token();
        self.tickets.insert(
            ticket.clone(),
            (
                session.to_string(),
                Instant::now() + Duration::from_secs(20),
            ),
        );
        Some(ticket)
    }
    pub fn consume_ticket(&mut self, ticket: &str) -> Option<String> {
        let (session, expires) = self.tickets.remove(ticket)?;
        if expires <= Instant::now() {
            return None;
        }
        self.get(&session)?;
        Some(session)
    }
}
