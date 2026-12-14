//! Auto Trích Xuất Tiên Thiên (NPC Bà Hạt Mít) + Auto Dùng Nhiều Item với delay riêng
//! + Tự quay lại Map / Khu / Tọa độ (X, Y) đã lưu sau khi kết nối lại.
//! Đối chiếu trực tiếp từ `DecompiledSource/Game1.Mod/AutoTrichXuat.cs`.

use nro_protocol::{
    build_char_move, build_confirm_menu, build_open_menu, build_request_change_zone,
    build_use_item, ActiveItemTime, Message, NpcEntry,
};

use crate::automation::{normalized, AutoContext, AutoEvent};
use crate::travel::map_key;
use crate::{
    AutoKind, AutoRunStatus, AutoTickOutput, AutoTrichXuatConfig, TrichXuatItemEntry,
    TrichXuatTelemetry,
};

pub const RECONNECT_ITEM_CHECK_DELAY_MS: u64 = 2_500;

/// Kiểm tra xem item trong danh sách có còn thời gian hiệu lực do server gửi qua `cmd = 65` hay không.
/// Trả về `Some(remaining_secs)` nếu còn hiệu lực, `None` nếu không còn hiển thị thời gian dùng.
pub fn find_active_server_item_time(
    entry: &TrichXuatItemEntry,
    active_times: &[ActiveItemTime],
    now: u64,
) -> Option<u32> {
    let item_norm = map_key(&strip_color_tags(&entry.item_name));
    if item_norm.len() < 3 {
        return None;
    }
    for active in active_times {
        if !active.is_active(now) {
            continue;
        }
        let text_norm = map_key(&strip_color_tags(&active.text));
        if text_norm.len() < 3 {
            continue;
        }
        if text_norm == item_norm || text_norm.contains(&item_norm) || item_norm.contains(&text_norm)
        {
            return Some(active.remaining_secs(now));
        }
    }
    None
}

pub const DEFAULT_BA_HAT_MIT_NPC_ID: i16 = 21;
pub const LOW_LINH_KHI_POLL_MS: u64 = 1_000;
pub const MAX_MENU_RETRIES: u8 = 8;
pub const MENU_TIMEOUT_MS: u64 = 2_500;
pub const WAIT_RESULT_TIMEOUT_MS: u64 = 1_500;
pub const ITEM_USE_PACING_MS: u64 = 250;
pub const ITEM_MISSING_RECHECK_MS: u64 = 5_000;
pub const MAX_ZONE_ATTEMPTS: u8 = 5;
pub const ZONE_RETRY_INTERVAL_MS: u64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmCheckResult {
    Ready,
    NotEnoughLinhKhi,
    OutOfBinh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogInspection {
    pub result: ConfirmCheckResult,
    pub required_linh_khi: Option<i64>,
    pub current_linh_khi: Option<i64>,
    pub binh_count: Option<i64>,
}

/// Xóa thẻ màu `|...|` (<= 8 ký tự) và `<...>` (<= 24 ký tự), giữ nguyên ký tự khác.
pub fn strip_color_tags(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '|' && i + 1 < chars.len() {
            if let Some(rel) = chars[i + 1..].iter().take(8).position(|&ch| ch == '|') {
                let end = i + 1 + rel;
                if !chars[i + 1..end].contains(&'\n') {
                    i = end + 1;
                    continue;
                }
            }
        } else if c == '<' && i + 1 < chars.len() {
            if let Some(rel) = chars[i + 1..].iter().take(24).position(|&ch| ch == '>') {
                let end = i + 1 + rel;
                if !chars[i + 1..end].contains(&'\n') {
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

pub fn is_cancel_option(norm: &str) -> bool {
    norm.is_empty()
        || norm.contains("từ chối")
        || norm.contains("đóng")
        || norm.contains("hủy")
        || norm.contains("quay lại")
        || norm.contains("thoát")
}

pub fn is_main_ba_hat_mit_menu(options: &[String]) -> bool {
    if options.len() < 3 {
        return false;
    }
    let keywords = [
        "phân rã",
        "luyện khí",
        "khảm",
        "kích hoạt",
        "quán đỉnh",
        "chuyển hóa",
        "cửa hàng",
        "trích xuất",
    ];
    let hits = options
        .iter()
        .filter(|opt| {
            let norm = normalized(opt);
            keywords.iter().any(|kw| norm.contains(kw))
        })
        .count();
    hits >= 2
}

pub fn select_main_menu_index(options: &[String]) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    for (idx, opt) in options.iter().enumerate() {
        let norm = normalized(opt);
        if !is_cancel_option(&norm) && norm.contains("trích xuất") {
            return Some(idx);
        }
    }
    if options.len() >= 2 {
        let fallback = options.len() - 2;
        if !is_cancel_option(&normalized(&options[fallback])) {
            return Some(fallback);
        }
    }
    None
}

pub fn select_confirm_menu_index(options: &[String]) -> Option<usize> {
    if options.is_empty() || is_main_ba_hat_mit_menu(options) {
        return None;
    }
    for (idx, opt) in options.iter().enumerate() {
        let norm = normalized(opt);
        if !is_cancel_option(&norm) && norm.contains("trích xuất") {
            return Some(idx);
        }
    }
    if !is_cancel_option(&normalized(&options[0])) {
        return Some(0);
    }
    None
}

pub fn is_trich_xuat_related_text(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let lower = strip_color_tags(text).to_lowercase();
    lower.contains("trích xuất")
        || lower.contains("tiên thiên")
        || lower.contains("bình ngưng khí")
        || lower.contains("linh khí hiện tại")
}

pub fn is_confirm_menu_match(chat: &str, options: &[String]) -> bool {
    if options.is_empty() || is_main_ba_hat_mit_menu(options) {
        return false;
    }
    if is_trich_xuat_related_text(chat) {
        return true;
    }
    options.iter().any(|opt| {
        let norm = normalized(opt);
        !is_cancel_option(&norm) && norm.contains("trích xuất")
    })
}

fn is_h_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{00a0}' | '\u{202f}')
}

fn trim_h_space_start(s: &str) -> &str {
    s.trim_start_matches(is_h_space)
}

/// Đọc số có dấu phân cách hàng nghìn (`.`, `,`, space), trả về `(giá_trị, số_byte_đã_đọc)`.
fn parse_grouped_number(s: &str) -> Option<(i64, usize)> {
    let mut digits = String::new();
    let mut consumed = 0usize;
    let mut iter = s.char_indices().peekable();
    let mut first = true;
    while let Some((idx, ch)) = iter.next() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            consumed = idx + ch.len_utf8();
            first = false;
        } else if !first
            && matches!(ch, '.' | ',' | ' ' | '\u{00a0}' | '\u{202f}')
            && iter.peek().is_some_and(|(_, next)| next.is_ascii_digit())
        {
            consumed = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse::<i64>().ok().map(|v| (v, consumed))
    }
}

fn skip_word_prefix<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    s.strip_prefix(kw).and_then(|rest| {
        if rest.is_empty() || !rest.chars().next().is_some_and(char::is_alphabetic) {
            Some(rest)
        } else {
            None
        }
    })
}

fn has_resource_error(text: &str, resource_terms: &[&str]) -> bool {
    const ERRORS: &[&str] = &[
        "không đủ",
        "chưa đủ",
        "thiếu",
        "không có",
        "đã hết",
        "hết",
    ];
    let clean = strip_color_tags(text).replace('\r', "\n").to_lowercase();
    for line in clean.lines() {
        for (pos, _) in line.char_indices() {
            let sub = &line[pos..];
            if pos > 0 && line[..pos].chars().last().is_some_and(char::is_alphabetic) {
                continue;
            }
            for &err in ERRORS {
                if let Some(after_err) = skip_word_prefix(sub, err) {
                    let mut rest = trim_h_space_start(after_err);
                    if rest.len() == after_err.len() {
                        continue;
                    }
                    if let Some((_, len)) = parse_grouped_number(rest) {
                        rest = trim_h_space_start(&rest[len..]);
                    }
                    if let Some(after_diem) = skip_word_prefix(rest, "điểm") {
                        rest = trim_h_space_start(after_diem);
                    }
                    if resource_terms
                        .iter()
                        .any(|term| skip_word_prefix(rest, term).is_some())
                    {
                        return true;
                    }
                }
            }
            for &term in resource_terms {
                if let Some(after_term) = skip_word_prefix(sub, term) {
                    let mut rest = trim_h_space_start(after_term);
                    if rest.len() == after_term.len() {
                        continue;
                    }
                    if let Some(after_cua) = skip_word_prefix(rest, "của bạn") {
                        rest = trim_h_space_start(after_cua);
                    }
                    if ERRORS
                        .iter()
                        .any(|err| skip_word_prefix(rest, err).is_some())
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn is_bag_full_text(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let lower = strip_color_tags(text).to_lowercase();
    lower.contains("hành trang đầy")
        || lower.contains("túi đầy")
        || lower.contains("hành trang đã đầy")
        || lower.contains("không đủ chỗ")
        || lower.contains("không đủ ô trống")
        || lower.contains("trống ít nhất")
}

pub fn is_out_of_binh_text(text: &str) -> bool {
    !text.is_empty() && has_resource_error(text, &["bình ngưng khí", "ngưng khí"])
}

pub fn is_not_enough_linh_khi_text(text: &str) -> bool {
    !text.is_empty() && has_resource_error(text, &["linh khí"])
}

/// Phân tích nội dung bảng xác nhận Trích Xuất: bám chặt từng nhãn, không đọc xuyên dòng.
pub fn inspect_confirm_dialog(chat: &str) -> DialogInspection {
    let mut required_linh_khi: Option<i64> = None;
    let mut current_linh_khi: Option<i64> = None;
    let mut binh_count: Option<i64> = None;

    if chat.is_empty() {
        return DialogInspection {
            result: ConfirmCheckResult::Ready,
            required_linh_khi,
            current_linh_khi,
            binh_count,
        };
    }

    let clean = strip_color_tags(chat).replace('\r', "\n");
    let lower = clean.to_lowercase();

    for line in lower.lines() {
        for (pos, _) in line.char_indices() {
            if pos > 0 && line[..pos].chars().last().is_some_and(char::is_alphabetic) {
                continue;
            }
            let sub = &line[pos..];

            if required_linh_khi.is_none() {
                for prefix in ["cần", "tối thiểu", "yêu cầu"] {
                    if let Some(after) = skip_word_prefix(sub, prefix) {
                        let rest = trim_h_space_start(after);
                        let rest = rest.strip_prefix(':').map(trim_h_space_start).unwrap_or(rest);
                        if let Some((num, len)) = parse_grouped_number(rest) {
                            let after_num = trim_h_space_start(&rest[len..]);
                            if skip_word_prefix(after_num, "linh khí").is_some() {
                                required_linh_khi = Some(num);
                                break;
                            }
                        }
                    }
                }
            }

            if current_linh_khi.is_none() {
                if let Some(after_lk) = skip_word_prefix(sub, "linh khí") {
                    let after_sp = trim_h_space_start(after_lk);
                    if after_sp.len() < after_lk.len() {
                        for qual in ["hiện tại", "của bạn", "đang có"] {
                            if let Some(after_q) = skip_word_prefix(after_sp, qual) {
                                let mut rest = trim_h_space_start(after_q);
                                if let Some(after_cb) = skip_word_prefix(rest, "của bạn") {
                                    rest = trim_h_space_start(after_cb);
                                }
                                let mut has_sep = rest.len() < after_q.len();
                                if let Some(after_sym) =
                                    rest.strip_prefix(':').or_else(|| rest.strip_prefix('='))
                                {
                                    rest = trim_h_space_start(after_sym);
                                    has_sep = true;
                                } else if let Some(after_la) = skip_word_prefix(rest, "là") {
                                    rest = trim_h_space_start(after_la);
                                    has_sep = true;
                                }
                                // Không nhận dấu phẩy/chữ như ", tạo ra 1 viên" ở dòng mô tả
                                if has_sep {
                                    if let Some((num, _)) = parse_grouped_number(rest) {
                                        current_linh_khi = Some(num);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if binh_count.is_none() {
                if let Some(after_b) = skip_word_prefix(sub, "bình ngưng khí") {
                    let rest = trim_h_space_start(after_b);
                    if let Some(after_paren) = rest.strip_prefix('(') {
                        let rest = trim_h_space_start(after_paren);
                        if let Some(after_co) = skip_word_prefix(rest, "có") {
                            let rest = trim_h_space_start(after_co);
                            let rest =
                                rest.strip_prefix(':').map(trim_h_space_start).unwrap_or(rest);
                            if let Some((num, len)) = parse_grouped_number(rest) {
                                let after_num = trim_h_space_start(&rest[len..]);
                                if after_num.starts_with(')') {
                                    binh_count = Some(num);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let result = if binh_count.is_some_and(|c| c <= 0) {
        ConfirmCheckResult::OutOfBinh
    } else if matches!((required_linh_khi, current_linh_khi), (Some(req), Some(cur)) if cur < req) {
        ConfirmCheckResult::NotEnoughLinhKhi
    } else if !(required_linh_khi.is_some() && current_linh_khi.is_some())
        && is_not_enough_linh_khi_text(&clean)
    {
        ConfirmCheckResult::NotEnoughLinhKhi
    } else {
        ConfirmCheckResult::Ready
    };

    DialogInspection {
        result,
        required_linh_khi,
        current_linh_khi,
        binh_count,
    }
}

pub fn is_extract_success_text(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let inspect = inspect_confirm_dialog(text);
    if inspect.required_linh_khi.is_some_and(|r| r > 0)
        && (inspect.current_linh_khi.is_some() || inspect.binh_count.is_some())
    {
        return false;
    }
    let lower = strip_color_tags(text).to_lowercase();
    (lower.contains("trích xuất")
        && (lower.contains("thành công") || lower.contains("tạo ra") || lower.contains("nhận được")))
        || (lower.contains("tiên thiên chi khí")
            && (lower.contains("nhận được") || lower.contains("thành công")))
}

fn find_ba_hat_mit(npcs: &[NpcEntry]) -> Option<&NpcEntry> {
    npcs.iter()
        .find(|npc| i16::from(npc.template_id) == DEFAULT_BA_HAT_MIT_NPC_ID)
}

fn is_bag_full(ctx: &AutoContext<'_>) -> bool {
    !ctx.bag.is_empty() && ctx.bag.iter().all(|slot| slot.is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ExtractPhase {
    OpenNpcMenu,
    WaitMainMenu,
    WaitConfirmMenu,
    WaitResult,
    Cooldown,
    LowLinhKhiPoll,
    Halted(String),
}

#[derive(Debug, Clone)]
struct ItemTimer {
    item_id: i16,
    next_use_at_ms: u64,
    notified_missing: bool,
}

#[derive(Debug, Clone)]
pub struct TrichXuatRunner {
    cfg: AutoTrichXuatConfig,
    phase: ExtractPhase,
    state_entered_at_ms: u64,
    next_extract_at_ms: u64,
    active_npc_id: i16,
    last_confirm_npc_id: Option<i16>,
    menu_retry_count: u8,
    extracts_done: u32,
    items_used: u32,
    status_label: String,
    item_status_label: String,
    last_linh_khi: Option<i64>,
    last_req_linh_khi: Option<i64>,
    last_binh_count: Option<i64>,
    zone_sync_pending: bool,
    zone_attempts: u8,
    last_zone_req_ms: Option<u64>,
    need_move_to_saved: bool,
    at_npc_for_extract: bool,
    item_timers: Vec<ItemTimer>,
    last_item_use_sent_at_ms: u64,
    pending_reconnect_item_check: bool,
    reconnect_check_ready_at: Option<u64>,
    reconnect_due_items: Vec<i16>,
}

impl TrichXuatRunner {
    pub fn new(cfg: AutoTrichXuatConfig) -> Self {
        let item_timers = Self::build_timers(&cfg, &[]);
        let zone_sync_pending = cfg.use_saved_location && cfg.saved_zone_id >= 0;
        let need_move_to_saved = cfg.use_saved_location && cfg.saved_x >= 0 && cfg.saved_y >= 0;
        Self {
            status_label: if cfg.extract_enabled {
                "Khởi động Auto Trích Xuất TT...".to_string()
            } else {
                "Chỉ chạy Auto Dùng Item".to_string()
            },
            item_status_label: if cfg.item_auto_enabled {
                "Chờ lượt dùng item...".to_string()
            } else {
                "Chưa bật dùng item".to_string()
            },
            cfg,
            phase: ExtractPhase::OpenNpcMenu,
            state_entered_at_ms: 0,
            next_extract_at_ms: 0,
            active_npc_id: DEFAULT_BA_HAT_MIT_NPC_ID,
            last_confirm_npc_id: None,
            menu_retry_count: 0,
            extracts_done: 0,
            items_used: 0,
            last_linh_khi: None,
            last_req_linh_khi: None,
            last_binh_count: None,
            zone_sync_pending,
            zone_attempts: 0,
            last_zone_req_ms: None,
            need_move_to_saved,
            at_npc_for_extract: false,
            item_timers,
            last_item_use_sent_at_ms: 0,
            pending_reconnect_item_check: false,
            reconnect_check_ready_at: None,
            reconnect_due_items: Vec::new(),
        }
    }

    fn build_timers(cfg: &AutoTrichXuatConfig, prev: &[ItemTimer]) -> Vec<ItemTimer> {
        cfg.items
            .iter()
            .map(|entry| {
                if let Some(old) = prev.iter().find(|t| t.item_id == entry.item_id) {
                    old.clone()
                } else {
                    ItemTimer {
                        item_id: entry.item_id,
                        next_use_at_ms: 0,
                        notified_missing: false,
                    }
                }
            })
            .collect()
    }

    pub fn sync_config(&mut self, cfg: &AutoTrichXuatConfig) {
        let was_extract = self.cfg.extract_enabled;
        let old_saved_zone = (self.cfg.use_saved_location, self.cfg.saved_zone_id);
        let old_saved_xy = (self.cfg.use_saved_location, self.cfg.saved_x, self.cfg.saved_y);
        self.item_timers = Self::build_timers(cfg, &self.item_timers);
        self.cfg = cfg.clone();

        if !was_extract && self.cfg.extract_enabled {
            self.phase = ExtractPhase::OpenNpcMenu;
            self.menu_retry_count = 0;
            self.next_extract_at_ms = 0;
        }
        if (self.cfg.use_saved_location, self.cfg.saved_zone_id) != old_saved_zone {
            self.zone_sync_pending = self.cfg.use_saved_location && self.cfg.saved_zone_id >= 0;
            self.zone_attempts = 0;
            self.last_zone_req_ms = None;
        }
        if (self.cfg.use_saved_location, self.cfg.saved_x, self.cfg.saved_y) != old_saved_xy {
            self.need_move_to_saved =
                self.cfg.use_saved_location && self.cfg.saved_x >= 0 && self.cfg.saved_y >= 0;
        }
    }

    pub fn reset_stats(&mut self) {
        self.extracts_done = 0;
        self.items_used = 0;
        self.last_linh_khi = None;
        self.last_req_linh_khi = None;
        self.last_binh_count = None;
    }

    pub fn resume_npc(&self) -> Option<i16> {
        (self.cfg.extract_enabled && !matches!(self.phase, ExtractPhase::Halted(_)))
            .then_some(DEFAULT_BA_HAT_MIT_NPC_ID)
    }

    pub fn prepare_reconnect(&mut self) {
        if self.cfg.item_auto_enabled && self.cfg.item_reuse_on_reconnect {
            self.pending_reconnect_item_check = true;
            self.reconnect_check_ready_at = None;
        }
        if matches!(
            self.phase,
            ExtractPhase::WaitMainMenu | ExtractPhase::WaitConfirmMenu | ExtractPhase::WaitResult
        ) {
            self.phase = ExtractPhase::OpenNpcMenu;
        }
        self.last_confirm_npc_id = None;
        self.menu_retry_count = 0;
        self.at_npc_for_extract = false;
        self.zone_sync_pending = self.cfg.use_saved_location && self.cfg.saved_zone_id >= 0;
        self.zone_attempts = 0;
        self.last_zone_req_ms = None;
        self.need_move_to_saved =
            self.cfg.use_saved_location && self.cfg.saved_x >= 0 && self.cfg.saved_y >= 0;
    }

    fn is_ba_hat_mit_id(&self, npc_id: i16) -> bool {
        npc_id == self.active_npc_id || npc_id == DEFAULT_BA_HAT_MIT_NPC_ID
    }

    fn return_to_saved_coords(&mut self, packets: &mut Vec<Message>, logs: &mut Vec<String>) {
        if self.cfg.use_saved_location && self.cfg.saved_x >= 0 && self.cfg.saved_y >= 0 {
            packets.push(build_char_move(self.cfg.saved_x, self.cfg.saved_y, false));
            self.at_npc_for_extract = false;
            logs.push(format!(
                "Quay lại tọa độ đã lưu ({}, {})",
                self.cfg.saved_x, self.cfg.saved_y
            ));
        }
    }

    fn telemetry(&self, now: u64) -> TrichXuatTelemetry {
        let next_extract_in_secs = match self.phase {
            ExtractPhase::Cooldown | ExtractPhase::LowLinhKhiPoll
                if self.next_extract_at_ms > now =>
            {
                self.next_extract_at_ms.saturating_sub(now).div_ceil(1000) as u32
            }
            _ => 0,
        };
        TrichXuatTelemetry {
            extracts_done: self.extracts_done,
            items_used: self.items_used,
            state_label: self.status_label.clone(),
            item_status_label: self.item_status_label.clone(),
            next_extract_in_secs,
            last_linh_khi: self.last_linh_khi,
            last_req_linh_khi: self.last_req_linh_khi,
            last_binh_count: self.last_binh_count,
        }
    }

    fn build_running(&self, now: u64, packets: Vec<Message>, logs: Vec<String>) -> AutoTickOutput {
        let log = logs.last().cloned();
        let step = if self.cfg.extract_enabled {
            self.status_label.clone()
        } else {
            self.item_status_label.clone()
        };
        AutoTickOutput {
            packets,
            status: AutoRunStatus::Running {
                kind: AutoKind::AutoTrichXuat,
                step,
                progress: format!("Trích: {} | Item: {}", self.extracts_done, self.items_used),
            },
            stopped: false,
            log,
            logs,
            san_boss_stats: None,
            trich_xuat_stats: Some(self.telemetry(now)),
            farm_quai_stats: None,
            ..Default::default()
        }
    }

    fn halt_or_stop(
        &mut self,
        now: u64,
        reason: String,
        mut packets: Vec<Message>,
        mut logs: Vec<String>,
    ) -> AutoTickOutput {
        self.status_label = reason.clone();
        self.last_confirm_npc_id = None;
        self.menu_retry_count = 0;
        self.return_to_saved_coords(&mut packets, &mut logs);
        if self.cfg.item_auto_enabled {
            self.phase = ExtractPhase::Halted(reason.clone());
            logs.push(format!(
                "Trích xuất dừng ({reason}); tiếp tục Auto Dùng Item."
            ));
            self.build_running(now, packets, logs)
        } else {
            logs.push(format!("Dừng Auto Trích Xuất TT: {reason}"));
            AutoTickOutput {
                packets,
                status: AutoRunStatus::Stopped {
                    kind: AutoKind::AutoTrichXuat,
                    reason: reason.clone(),
                },
                stopped: true,
                log: Some(reason),
                logs,
                san_boss_stats: None,
                trich_xuat_stats: Some(self.telemetry(now)),
                farm_quai_stats: None,
                ..Default::default()
            }
        }
    }

    fn run_item_auto(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        packets: &mut Vec<Message>,
        logs: &mut Vec<String>,
    ) {
        if !self.cfg.item_auto_enabled {
            return;
        }
        if !self.cfg.item_use_by_timer && !self.cfg.item_reuse_on_reconnect {
            self.item_status_label = "Chưa bật chế độ dùng (thời gian / reconnect)".to_string();
            return;
        }
        if self.cfg.items.is_empty() {
            self.item_status_label = "Danh sách item trống".to_string();
            return;
        }
        let has_enabled = self.cfg.items.iter().any(|it| it.enabled);
        if !has_enabled {
            self.item_status_label = "Chưa tích chọn item nào".to_string();
            return;
        }

        // Đồng bộ thời gian hiệu lực thật từ server (cmd 65)
        for idx in 0..self.cfg.items.len() {
            let entry = &self.cfg.items[idx];
            if !entry.enabled {
                continue;
            }
            if let Some(rem_secs) =
                find_active_server_item_time(entry, ctx.active_item_times, now)
            {
                if rem_secs > 0 {
                    self.item_timers[idx].next_use_at_ms =
                        now.saturating_add(u64::from(rem_secs) * 1_000);
                    self.reconnect_due_items.retain(|&id| id != entry.item_id);
                }
            }
        }

        // Sau reconnect: chờ 2.5s cho server gửi đủ cmd 65; item nào không còn hiệu lực sẽ dùng lại ngay
        if self.pending_reconnect_item_check && self.cfg.item_reuse_on_reconnect {
            let ready_at = *self
                .reconnect_check_ready_at
                .get_or_insert_with(|| now.saturating_add(RECONNECT_ITEM_CHECK_DELAY_MS));
            if now < ready_at {
                self.item_status_label = "Chờ server đồng bộ thời gian item sau reconnect...".into();
                return;
            }
            self.pending_reconnect_item_check = false;
            self.reconnect_check_ready_at = None;
            for entry in &self.cfg.items {
                if !entry.enabled || entry.item_id <= 0 {
                    continue;
                }
                let still_active =
                    find_active_server_item_time(entry, ctx.active_item_times, now).is_some();
                if !still_active && !self.reconnect_due_items.contains(&entry.item_id) {
                    self.reconnect_due_items.push(entry.item_id);
                }
            }
        }

        if self.last_item_use_sent_at_ms > 0
            && now.saturating_sub(self.last_item_use_sent_at_ms) < ITEM_USE_PACING_MS
        {
            return;
        }

        for idx in 0..self.cfg.items.len() {
            let entry = &self.cfg.items[idx];
            if !entry.enabled {
                continue;
            }
            let is_reconnect_due = self.reconnect_due_items.contains(&entry.item_id);
            let timer = &mut self.item_timers[idx];
            let is_timer_due =
                self.cfg.item_use_by_timer && (timer.next_use_at_ms == 0 || now >= timer.next_use_at_ms);
            if !is_reconnect_due && !is_timer_due {
                continue;
            }
            let slot = ctx.bag.iter().position(|slot| {
                slot.as_ref()
                    .is_some_and(|item| item.template_id == entry.item_id && item.quantity > 0)
            });
            let Some(slot) = slot else {
                self.reconnect_due_items.retain(|&id| id != entry.item_id);
                if !timer.notified_missing {
                    timer.notified_missing = true;
                    let label = if entry.item_name.trim().is_empty() {
                        format!("ID {}", entry.item_id)
                    } else {
                        entry.item_name.clone()
                    };
                    self.item_status_label = format!("Hết {label} trong túi");
                    logs.push(format!("Auto Dùng Item: hết {label} trong túi (thử lại sau 5s)"));
                }
                timer.next_use_at_ms = now.saturating_add(ITEM_MISSING_RECHECK_MS);
                continue;
            };
            timer.notified_missing = false;
            if let Ok(slot_i8) = i8::try_from(slot) {
                packets.push(build_use_item(0, 1, slot_i8, -1));
                let delay_sec = u64::from(entry.delay_seconds.clamp(5, 86_400) as u32);
                timer.next_use_at_ms = now.saturating_add(delay_sec * 1000);
                self.reconnect_due_items.retain(|&id| id != entry.item_id);
                self.last_item_use_sent_at_ms = now;
                self.items_used = self.items_used.saturating_add(1);
                let label = if entry.item_name.trim().is_empty() {
                    format!("ID {}", entry.item_id)
                } else {
                    entry.item_name.clone()
                };
                if is_reconnect_due {
                    self.item_status_label = format!("Đã dùng lại {label} sau reconnect");
                    logs.push(format!(
                        "Auto Dùng Item: dùng lại {label} (#{}) sau reconnect vì hết tác dụng",
                        entry.item_id
                    ));
                } else {
                    self.item_status_label = format!("Đã dùng {label} (delay {delay_sec}s)");
                    logs.push(format!("Đã dùng item {label} (#{}) tại ô {slot}", entry.item_id));
                }
                return;
            }
        }
    }

    pub fn resume(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        self.tick(now, ctx)
    }

    pub fn tick(&mut self, now: u64, ctx: &AutoContext<'_>) -> AutoTickOutput {
        if !self.cfg.extract_enabled && !self.cfg.item_auto_enabled {
            let reason = "Hãy bật Auto Trích Xuất hoặc Auto Dùng Item".to_string();
            return AutoTickOutput {
                packets: Vec::new(),
                status: AutoRunStatus::Stopped {
                    kind: AutoKind::AutoTrichXuat,
                    reason: reason.clone(),
                },
                stopped: true,
                log: Some(reason),
                logs: Vec::new(),
                san_boss_stats: None,
                trich_xuat_stats: Some(self.telemetry(now)),
                farm_quai_stats: None,
                ..Default::default()
            };
        }

        let mut packets = Vec::new();
        let mut logs = Vec::new();

        // 1. Đồng bộ Khu đã lưu (tối đa 5 lần; nếu khu đầy vẫn tiếp tục ở khu hiện tại)
        if self.zone_sync_pending {
            if ctx.zone_id == self.cfg.saved_zone_id {
                self.zone_sync_pending = false;
                logs.push(format!("Đã về đúng Khu {} đã lưu", self.cfg.saved_zone_id));
            } else if self
                .last_zone_req_ms
                .is_none_or(|t| now.saturating_sub(t) >= ZONE_RETRY_INTERVAL_MS)
            {
                if self.zone_attempts < MAX_ZONE_ATTEMPTS {
                    self.zone_attempts += 1;
                    self.last_zone_req_ms = Some(now);
                    packets.push(build_request_change_zone(self.cfg.saved_zone_id, -1));
                    self.status_label = format!(
                        "Đang về Khu {} ({}/{})",
                        self.cfg.saved_zone_id, self.zone_attempts, MAX_ZONE_ATTEMPTS
                    );
                    logs.push(format!(
                        "Gửi đổi về Khu {} (lần {}/{})",
                        self.cfg.saved_zone_id, self.zone_attempts, MAX_ZONE_ATTEMPTS
                    ));
                    return self.build_running(now, packets, logs);
                }
                self.zone_sync_pending = false;
                logs.push(format!(
                    "Không vào được Khu {} sau {} lần (có thể khu đầy); tiếp tục Auto tại Khu {}.",
                    self.cfg.saved_zone_id, MAX_ZONE_ATTEMPTS, ctx.zone_id
                ));
            } else {
                return self.build_running(now, packets, logs);
            }
        }

        // 2. Di chuyển về tọa độ (X, Y) đã lưu ngay sau khi vào đúng Map/Khu
        if self.need_move_to_saved {
            self.need_move_to_saved = false;
            if self.cfg.use_saved_location && self.cfg.saved_x >= 0 && self.cfg.saved_y >= 0 {
                packets.push(build_char_move(self.cfg.saved_x, self.cfg.saved_y, false));
                self.at_npc_for_extract = false;
                logs.push(format!(
                    "Đã quay về tọa độ đã lưu ({}, {})",
                    self.cfg.saved_x, self.cfg.saved_y
                ));
            }
        }

        // 3. State machine Auto Trích Xuất Tiên Thiên
        if self.cfg.extract_enabled {
            match self.phase.clone() {
                ExtractPhase::Halted(_) => {}
                ExtractPhase::OpenNpcMenu => {
                    if now < self.state_entered_at_ms {
                        // Đợi delay retry trước khi mở lại menu
                    } else if is_bag_full(ctx) {
                        return self.halt_or_stop(
                            now,
                            "Hành trang đầy!".to_string(),
                            packets,
                            logs,
                        );
                    } else if let Some(npc) = find_ba_hat_mit(ctx.npcs) {
                        let npc_id = i16::from(npc.template_id);
                        self.active_npc_id = npc_id;
                        if (i32::from(npc.x) - i32::from(ctx.x)).abs() >= 50
                            || (i32::from(npc.y) - i32::from(ctx.y)).abs() >= 60
                            || !self.at_npc_for_extract
                        {
                            packets.push(build_char_move(
                                npc.x,
                                npc.y.saturating_sub(1),
                                false,
                            ));
                            self.at_npc_for_extract = true;
                        }
                        packets.push(build_open_menu(npc_id));
                        self.phase = ExtractPhase::WaitMainMenu;
                        self.state_entered_at_ms = now;
                        self.status_label = "Đang mở menu Bà Hạt Mít...".to_string();
                    } else {
                        return self.halt_or_stop(
                            now,
                            "Không tìm thấy Bà Hạt Mít ở map này!".to_string(),
                            packets,
                            logs,
                        );
                    }
                }
                ExtractPhase::WaitMainMenu | ExtractPhase::WaitConfirmMenu => {
                    if now.saturating_sub(self.state_entered_at_ms) >= MENU_TIMEOUT_MS {
                        self.menu_retry_count = self.menu_retry_count.saturating_add(1);
                        if self.menu_retry_count > MAX_MENU_RETRIES {
                            self.menu_retry_count = 0;
                            let delay_ms =
                                u64::from(self.cfg.extract_delay_seconds.clamp(1, 86_400) as u32)
                                    * 1000;
                            self.next_extract_at_ms = now.saturating_add(delay_ms);
                            self.phase = ExtractPhase::Cooldown;
                            self.state_entered_at_ms = now;
                            self.status_label = "Quá thời gian menu - Chờ lượt sau".to_string();
                            logs.push("Quá 8 lần thử menu Bà Hạt Mít; chờ chu kỳ sau.".to_string());
                            self.return_to_saved_coords(&mut packets, &mut logs);
                        } else {
                            let retry_ms =
                                u64::from(self.cfg.menu_retry_delay_ms.clamp(100, 5_000) as u32);
                            self.phase = ExtractPhase::OpenNpcMenu;
                            self.state_entered_at_ms = now.saturating_add(retry_ms);
                            self.status_label = format!(
                                "Thử mở lại menu ({}/{})...",
                                self.menu_retry_count, MAX_MENU_RETRIES
                            );
                        }
                    }
                }
                ExtractPhase::WaitResult => {
                    if now.saturating_sub(self.state_entered_at_ms) >= WAIT_RESULT_TIMEOUT_MS {
                        let delay_ms =
                            u64::from(self.cfg.extract_delay_seconds.clamp(1, 86_400) as u32)
                                * 1000;
                        self.next_extract_at_ms = now.saturating_add(delay_ms);
                        self.phase = ExtractPhase::Cooldown;
                        self.state_entered_at_ms = now;
                        self.status_label = "Chưa xác nhận kết quả - Chờ lượt sau".to_string();
                        self.return_to_saved_coords(&mut packets, &mut logs);
                    }
                }
                ExtractPhase::Cooldown | ExtractPhase::LowLinhKhiPoll => {
                    if now >= self.next_extract_at_ms {
                        self.menu_retry_count = 0;
                        self.phase = ExtractPhase::OpenNpcMenu;
                        self.state_entered_at_ms = now;
                        if !is_bag_full(ctx) {
                            if let Some(npc) = find_ba_hat_mit(ctx.npcs) {
                                let npc_id = i16::from(npc.template_id);
                                self.active_npc_id = npc_id;
                                if (i32::from(npc.x) - i32::from(ctx.x)).abs() >= 50
                                    || (i32::from(npc.y) - i32::from(ctx.y)).abs() >= 60
                                    || !self.at_npc_for_extract
                                {
                                    packets.push(build_char_move(
                                        npc.x,
                                        npc.y.saturating_sub(1),
                                        false,
                                    ));
                                    self.at_npc_for_extract = true;
                                }
                                packets.push(build_open_menu(npc_id));
                                self.phase = ExtractPhase::WaitMainMenu;
                                self.state_entered_at_ms = now;
                                self.status_label = "Đang mở menu Bà Hạt Mít...".to_string();
                            }
                        }
                    }
                }
            }
        }

        // 4. Auto Dùng Nhiều Item song song (không chờ Trích Xuất)
        self.run_item_auto(now, ctx, &mut packets, &mut logs);

        self.build_running(now, packets, logs)
    }

    fn handle_server_text(
        &mut self,
        now: u64,
        text: &str,
        packets: &mut Vec<Message>,
        logs: &mut Vec<String>,
    ) -> Option<AutoTickOutput> {
        if is_bag_full_text(text) {
            return Some(self.halt_or_stop(
                now,
                "Hành trang đầy!".to_string(),
                std::mem::take(packets),
                std::mem::take(logs),
            ));
        }
        let inspect = inspect_confirm_dialog(text);
        if inspect.required_linh_khi.is_some() {
            self.last_req_linh_khi = inspect.required_linh_khi;
        }
        if inspect.current_linh_khi.is_some() {
            self.last_linh_khi = inspect.current_linh_khi;
        }
        if inspect.binh_count.is_some() {
            self.last_binh_count = inspect.binh_count;
        }
        if inspect.result == ConfirmCheckResult::OutOfBinh
            || (inspect.binh_count.is_none() && is_out_of_binh_text(text))
        {
            return Some(self.halt_or_stop(
                now,
                "Hết Bình Ngưng Khí!".to_string(),
                std::mem::take(packets),
                std::mem::take(logs),
            ));
        }
        if inspect.result == ConfirmCheckResult::NotEnoughLinhKhi {
            self.menu_retry_count = 0;
            self.next_extract_at_ms = now.saturating_add(LOW_LINH_KHI_POLL_MS);
            self.phase = ExtractPhase::LowLinhKhiPoll;
            self.state_entered_at_ms = now;
            self.status_label = "Chưa đủ linh khí - Quét 1s/lần".to_string();
            self.return_to_saved_coords(packets, logs);
            return None;
        }
        if matches!(self.phase, ExtractPhase::WaitResult) && is_extract_success_text(text) {
            self.extracts_done = self.extracts_done.saturating_add(1);
            self.menu_retry_count = 0;
            let delay_sec = self.cfg.extract_delay_seconds.clamp(1, 86_400) as u32;
            self.next_extract_at_ms = now.saturating_add(u64::from(delay_sec) * 1000);
            self.phase = ExtractPhase::Cooldown;
            self.state_entered_at_ms = now;
            self.status_label = format!("Đã trích #{} - Chờ {delay_sec}s", self.extracts_done);
            logs.push(format!(
                "Trích xuất Tiên Thiên thành công (#{}) — nghỉ {delay_sec}s",
                self.extracts_done
            ));
            self.return_to_saved_coords(packets, logs);
        }
        None
    }

    pub fn on_event(
        &mut self,
        now: u64,
        ctx: &AutoContext<'_>,
        event: AutoEvent<'_>,
    ) -> AutoTickOutput {
        if !self.cfg.extract_enabled || matches!(self.phase, ExtractPhase::Halted(_)) {
            return self.tick(now, ctx);
        }

        let mut packets = Vec::new();
        let mut logs = Vec::new();

        match event {
            AutoEvent::Menu(menu) if !menu.options.is_empty() => {
                // Bước 1: Menu chính Bà Hạt Mít
                if matches!(
                    self.phase,
                    ExtractPhase::WaitMainMenu | ExtractPhase::OpenNpcMenu
                ) && (self.is_ba_hat_mit_id(menu.npc_id) || is_main_ba_hat_mit_menu(&menu.options))
                {
                    let Some(main_idx) = select_main_menu_index(&menu.options) else {
                        return self.halt_or_stop(
                            now,
                            "Không tìm thấy nút Trích xuất Tiên Thiên".to_string(),
                            packets,
                            logs,
                        );
                    };
                    self.active_npc_id = menu.npc_id;
                    self.status_label = "Chọn Trích xuất Tiên Thiên...".to_string();
                    self.phase = ExtractPhase::WaitConfirmMenu;
                    self.state_entered_at_ms = now;
                    packets.push(build_confirm_menu(menu.npc_id, main_idx as i8));
                    return self.build_running(now, packets, logs);
                }

                // Bước 2: Bảng xác nhận (hỗ trợ cả NPC ảo khác ID 21)
                if matches!(self.phase, ExtractPhase::WaitConfirmMenu)
                    && (self.is_ba_hat_mit_id(menu.npc_id)
                        || is_confirm_menu_match(&menu.say, &menu.options))
                    && !is_main_ba_hat_mit_menu(&menu.options)
                {
                    self.last_confirm_npc_id = Some(menu.npc_id);
                    if is_bag_full_text(&menu.say) {
                        return self.halt_or_stop(
                            now,
                            "Hành trang đầy!".to_string(),
                            packets,
                            logs,
                        );
                    }
                    let inspect = inspect_confirm_dialog(&menu.say);
                    if inspect.required_linh_khi.is_some() {
                        self.last_req_linh_khi = inspect.required_linh_khi;
                    }
                    if inspect.current_linh_khi.is_some() {
                        self.last_linh_khi = inspect.current_linh_khi;
                    }
                    if inspect.binh_count.is_some() {
                        self.last_binh_count = inspect.binh_count;
                    }
                    if inspect.result == ConfirmCheckResult::OutOfBinh
                        || (inspect.binh_count.is_none() && is_out_of_binh_text(&menu.say))
                    {
                        return self.halt_or_stop(
                            now,
                            "Hết Bình Ngưng Khí!".to_string(),
                            packets,
                            logs,
                        );
                    }
                    if inspect.result == ConfirmCheckResult::NotEnoughLinhKhi {
                        self.menu_retry_count = 0;
                        self.next_extract_at_ms = now.saturating_add(LOW_LINH_KHI_POLL_MS);
                        self.phase = ExtractPhase::LowLinhKhiPoll;
                        self.state_entered_at_ms = now;
                        self.status_label = match (inspect.current_linh_khi, inspect.required_linh_khi) {
                            (Some(cur), Some(req)) => {
                                format!("Thiếu linh khí ({cur}/{req}) - Quét 1s")
                            }
                            _ => "Thiếu linh khí - Quét 1s".to_string(),
                        };
                        self.return_to_saved_coords(&mut packets, &mut logs);
                        return self.build_running(now, packets, logs);
                    }
                    if is_bag_full(ctx) {
                        return self.halt_or_stop(
                            now,
                            "Hành trang đầy!".to_string(),
                            packets,
                            logs,
                        );
                    }
                    let Some(confirm_idx) = select_confirm_menu_index(&menu.options) else {
                        return self.halt_or_stop(
                            now,
                            "Không tìm thấy nút xác nhận Trích xuất".to_string(),
                            packets,
                            logs,
                        );
                    };
                    self.menu_retry_count = 0;
                    self.phase = ExtractPhase::WaitResult;
                    self.state_entered_at_ms = now;
                    self.status_label = "Đang trích xuất...".to_string();
                    packets.push(build_confirm_menu(menu.npc_id, confirm_idx as i8));
                    return self.build_running(now, packets, logs);
                }
            }
            AutoEvent::NpcSay(say) if !say.text.is_empty() => {
                if self.is_ba_hat_mit_id(say.npc_id)
                    || self.last_confirm_npc_id == Some(say.npc_id)
                    || matches!(self.phase, ExtractPhase::WaitResult)
                    || is_trich_xuat_related_text(&say.text)
                {
                    if let Some(stop_out) =
                        self.handle_server_text(now, &say.text, &mut packets, &mut logs)
                    {
                        return stop_out;
                    }
                }
            }
            AutoEvent::Info(text) if !text.is_empty() => {
                if let Some(stop_out) =
                    self.handle_server_text(now, text, &mut packets, &mut logs)
                {
                    return stop_out;
                }
            }
            _ => {}
        }

        self.build_running(now, packets, logs)
    }
}
