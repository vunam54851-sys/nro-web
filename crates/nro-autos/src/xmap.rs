//! Xmap + Capsule Navigator — bay thẳng tới bất kỳ `map_id` nào bằng cách kết hợp
//! Capsule VIP (194) / Thường (193) + đồ thị Waypoint / NPC Warp port từ `XmapData.cs`.

use std::collections::{HashMap, VecDeque};

use nro_protocol::{
    build_capsule_select, build_char_move, build_confirm_menu, build_get_map_offline,
    build_open_menu, build_request_change_map, CapsuleDestination, MapWaypointEntry, Message,
    NpcEntry, ITEM_ID_CAPSULE_NORMAL, ITEM_ID_CAPSULE_VIP,
};

use crate::travel::map_key;

/// Bảng tên bản đồ chuẩn theo `map_id` (0..164), đối chiếu `XmapController.cs:7`.
pub const MAP_NAMES: &[&str] = &[
    "Làng Aru",
    "Đồi hoa cúc",
    "Thung lũng tre",
    "Rừng nấm",
    "Rừng xương",
    "Đảo Kamê",
    "Đông Karin",
    "Làng Mori",
    "Đồi nấm tím",
    "Thị trấn Moori",
    "Thung lũng Namếc",
    "Thung lũng Maima",
    "Vực maima",
    "Đảo Guru",
    "Làng Kakarot",
    "Đồi hoang",
    "Làng Plant",
    "Rừng nguyên sinh",
    "Rừng thông Xayda",
    "Thành phố Vegeta",
    "Vách núi đen",
    "Nhà Gôhan",
    "Nhà Moori",
    "Nhà Broly",
    "Trạm tàu vũ trụ",
    "Trạm tàu vũ trụ",
    "Trạm tàu vũ trụ",
    "Rừng Bamboo",
    "Rừng dương xỉ",
    "Nam Kamê",
    "Đảo Bulông",
    "Núi hoa vàng",
    "Núi hoa tím",
    "Nam Guru",
    "Đông Nam Guru",
    "Rừng cọ",
    "Rừng đá",
    "Thung lũng đen",
    "Bờ vực đen",
    "Vách núi Aru",
    "Vách núi Moori",
    "Vực Plant",
    "Vách núi Aru",
    "Vách núi Moori",
    "Vách núi Kakarot",
    "Thần điện",
    "Tháp Karin",
    "Rừng Karin",
    "Hành tinh Kaio",
    "Phòng tập thời gian",
    "Thánh địa Kaio",
    "Đấu trường",
    "Đại hội võ thuật",
    "Tường thành 1",
    "Tầng 3",
    "Tầng 1",
    "Tầng 2",
    "Tầng 4",
    "Tường thành 2",
    "Tường thành 3",
    "Trại độc nhãn 1",
    "Trại độc nhãn 2",
    "Trại độc nhãn 3",
    "Trại lính Fide",
    "Núi dây leo",
    "Núi cây quỷ",
    "Trại qủy già",
    "Vực chết",
    "Thung lũng Nappa",
    "Vực cấm",
    "Núi Appule",
    "Căn cứ Raspberry",
    "Thung lũng Raspberry",
    "Thung lũng chết",
    "Đồi cây Fide",
    "Khe núi tử thần",
    "Núi đá",
    "Rừng đá",
    "Lãnh địa Fize",
    "Núi khỉ đỏ",
    "Núi khỉ vàng",
    "Hang quỷ chim",
    "Núi khỉ đen",
    "Hang khỉ đen",
    "Siêu Thị",
    "Hành tinh M-2",
    "Hành tinh Polaris",
    "Hành tinh Cretaceous",
    "Hành tinh Monmaasu",
    "Hành tinh Rudeeze",
    "Hành tinh Gelbo",
    "Hành tinh Tigere",
    "Thành phố phía đông",
    "Thành phố phía nam",
    "Đảo Balê",
    "95",
    "Cao nguyên",
    "Thành phố phía bắc",
    "Ngọn núi phía bắc",
    "Thung lũng phía bắc",
    "Thị trấn Ginder",
    "101",
    "Nhà Bunma",
    "Võ đài Xên bọ hung",
    "Sân sau siêu thị",
    "Cánh đồng tuyết",
    "Rừng tuyết",
    "Núi tuyết",
    "Dòng sông băng",
    "Rừng băng",
    "Hang băng",
    "Đông Nam Karin",
    "Võ đài Hạt Mít",
    "Đại hội võ thuật",
    "Cổng phi thuyền",
    "Phòng chờ",
    "Thánh địa Kaio",
    "Cửa Ải 1",
    "Cửa Ải 2",
    "Cửa Ải 3",
    "Phòng chỉ huy",
    "Đấu trường",
    "Ngũ Hành Sơn",
    "Ngũ Hành Sơn",
    "Ngũ Hành Sơn",
    "Võ đài Bang",
    "Thành phố Santa",
    "Cổng phi thuyền",
    "Bụng Mabư",
    "Đại hội võ thuật",
    "Đại hội võ thuật Vũ Trụ",
    "Hành Tinh Yardart",
    "Hành Tinh Yardart 2",
    "Hành Tinh Yardart 3",
    "Đại hội võ thuật Vũ Trụ 6-7",
    "Động hải tặc",
    "Hang Bạch Tuộc",
    "Động kho báu",
    "Cảng hải tặc",
    "Hành tinh Potaufeu",
    "Hang động Potaufeu",
    "Con đường rắn độc",
    "Con đường rắn độc",
    "Con đường rắn độc",
    "Hoang mạc",
    "Võ Đài Siêu Cấp",
    "Tây Karin",
    "Sa mạc",
    "Lâu đài Lychee",
    "Thành phố Santa",
    "Lôi Đài",
    "Hành tinh bóng tối",
    "Vùng đất băng giá",
    "Lãnh địa bang hội",
    "Hành tinh Bill",
    "Hành tinh ngục tù",
    "Tây thánh địa",
    "Đông thánh Địa",
    "Bắc thánh địa",
    "Nam thánh Địa",
    "Khu hang động",
    "Bìa rừng nguyên thủy",
    "Rừng nguyên thủy",
    "Làng Plant nguyên thủy",
    "Tranh ngọc Namếc",
];

/// Chuỗi waypoint 2 chiều (`XmapData.cs:17-22`).
const WAYPOINT_CHAINS: &[&[u8]] = &[
    &[42, 0, 1, 2, 3, 4, 5, 6],
    &[3, 27, 28, 29, 30],
    &[2, 24],
    &[1, 47, 46, 45],
    &[5, 29],
    &[47, 111],
    &[53, 58, 59, 60, 61, 62, 55, 56, 54, 57],
    &[53, 27],
    &[43, 7, 8, 9, 11, 12, 13, 10],
    &[11, 31, 32, 33, 34],
    &[9, 25],
    &[13, 33],
    &[52, 44, 14, 15, 16, 17, 18, 20, 19],
    &[17, 35, 36, 37, 38],
    &[16, 26],
    &[20, 37],
    &[68, 69, 70, 71, 72, 64, 65, 63, 66, 67, 73, 74, 75, 76, 77, 81, 82, 83, 79, 80],
    &[102, 92, 93, 94, 96, 97, 98, 99, 100, 103],
    &[109, 108, 107, 110, 106],
    &[109, 105],
    &[109, 106],
    &[106, 107],
    &[108, 105],
    &[131, 132, 133],
    &[80, 105],
    &[160, 161, 162, 163],
    &[139, 140],
    &[149, 147, 152, 151, 148],
    &[122, 123, 124],
    // Nhà -> Làng
    &[21, 0],
    &[22, 7],
    &[23, 14],
];

/// Cạnh chuyển map qua NPC menu: `(from_map, to_map, npc_id, selects)` (`XmapData.cs:9-15`).
const NPC_WARPS: &[(u8, u8, i16, &[i8])] = &[
    (24, 25, 10, &[0]),
    (25, 24, 11, &[0]),
    (45, 48, 19, &[3]),
    (48, 45, 20, &[3, 0]),
    (48, 50, 20, &[3, 1]),
    (50, 48, 44, &[0]),
    (24, 26, 10, &[1]),
    (26, 24, 12, &[0]),
    (25, 26, 11, &[1]),
    (26, 25, 12, &[1]),
    (24, 84, 10, &[2]),
    (25, 84, 11, &[2]),
    (26, 84, 12, &[2]),
    (19, 68, 12, &[1]),
    (68, 19, 12, &[0]),
    (80, 131, 60, &[0]),
    (27, 102, 38, &[1]),
    (28, 102, 38, &[1]),
    (29, 102, 38, &[1]),
    (102, 24, 38, &[1]),
    (27, 53, 25, &[0]),
    (52, 129, 23, &[3]),
    (0, 149, 67, &[3, 0]),
    (139, 25, 63, &[1]),
    (139, 26, 63, &[2]),
    (24, 139, 63, &[0]),
    (139, 24, 63, &[0]),
    (19, 126, 53, &[0]),
    (126, 19, 53, &[0]),
    (0, 122, 49, &[0]),
    (80, 160, 60, &[0]),
    (5, 153, 13, &[3]),
    (153, 156, 47, &[0]),
];

pub fn map_name_by_id(map_id: u8) -> &'static str {
    MAP_NAMES.get(map_id as usize).copied().unwrap_or("")
}

/// Tìm `map_id` từ tên map trong danh sách Capsule (hỗ trợ cả "Về chỗ cũ: ...").
pub fn resolve_capsule_map_id(name: &str, planet_hint: &str) -> Option<u8> {
    let raw = map_key(name);
    if raw.is_empty() {
        return None;
    }
    let clean = raw
        .strip_prefix("ve cho cu:")
        .map(|s| strip_zone_tag(s.trim()))
        .unwrap_or(&raw);
    if clean == "ve nha" {
        return None; // phụ thuộc hành tinh, xử lý riêng nếu cần
    }
    // Các tên trùng lặp phân biệt bằng planet_hint ("Trái Đất" / "Namếc" / "Xayda")
    let planet = map_key(planet_hint);
    if clean == "tram tau vu tru" {
        if planet.contains("namec") {
            return Some(25);
        }
        if planet.contains("xayda") {
            return Some(26);
        }
        return Some(24);
    }
    if clean == "rung da" {
        if planet.contains("nappa") || planet.contains("fide") {
            return Some(77);
        }
        return Some(36);
    }
    for (id, &mname) in MAP_NAMES.iter().enumerate() {
        if map_key(mname) == clean {
            return u8::try_from(id).ok();
        }
    }
    None
}

fn strip_zone_tag(s: &str) -> &str {
    for (open, close) in [("(", ")"), ("[", "]")] {
        if let Some(body) = s.strip_suffix(close) {
            if let Some((before, inside)) = body.rsplit_once(open) {
                if inside.trim().starts_with("khu ") {
                    return before.trim();
                }
            }
        }
    }
    if let Some((before, _)) = s.rsplit_once("- khu ") {
        return before.trim();
    }
    s
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapEdgeKind {
    Waypoint,
    NpcMenu { npc_id: i16, selects: Vec<i8> },
    Capsule { index: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEdge {
    pub to: u8,
    pub kind: MapEdgeKind,
}

fn build_base_graph() -> HashMap<u8, Vec<MapEdge>> {
    let mut adj: HashMap<u8, Vec<MapEdge>> = HashMap::new();
    for chain in WAYPOINT_CHAINS {
        for pair in chain.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            adj.entry(a).or_default().push(MapEdge {
                to: b,
                kind: MapEdgeKind::Waypoint,
            });
            adj.entry(b).or_default().push(MapEdge {
                to: a,
                kind: MapEdgeKind::Waypoint,
            });
        }
    }
    for &(from, to, npc_id, selects) in NPC_WARPS {
        adj.entry(from).or_default().push(MapEdge {
            to,
            kind: MapEdgeKind::NpcMenu {
                npc_id,
                selects: selects.to_vec(),
            },
        });
    }
    adj
}

/// Tìm đường ngắn nhất từ `start_map` tới `target_map` bằng BFS.
/// Nếu có `capsule_entries`, thêm các cạnh Capsule từ `start_map` để có thể nhảy thẳng tới điểm neo gần nhất.
pub fn find_shortest_path(
    start_map: u8,
    target_map: u8,
    capsule_entries: Option<&[CapsuleDestination]>,
) -> Option<Vec<MapEdge>> {
    if start_map == target_map {
        return Some(Vec::new());
    }
    let mut adj = build_base_graph();
    if let Some(entries) = capsule_entries {
        let cap_list = adj.entry(start_map).or_default();
        for (idx, dest) in entries.iter().enumerate() {
            if let Some(dest_id) = resolve_capsule_map_id(&dest.map_name, &dest.planet_name) {
                if dest_id != start_map {
                    if let Ok(index) = u8::try_from(idx) {
                        // Ưu tiên đặt Capsule ở đầu để BFS ưu tiên bay thẳng khi cùng độ dài
                        cap_list.insert(
                            0,
                            MapEdge {
                                to: dest_id,
                                kind: MapEdgeKind::Capsule { index },
                            },
                        );
                    }
                }
            }
        }
    }

    let mut visited = [false; 256];
    let mut parent: HashMap<u8, (u8, MapEdge)> = HashMap::new();
    let mut q = VecDeque::new();
    visited[start_map as usize] = true;
    q.push_back(start_map);

    while let Some(curr) = q.pop_front() {
        if curr == target_map {
            let mut path = Vec::new();
            let mut node = target_map;
            while let Some((prev, edge)) = parent.get(&node) {
                path.push(edge.clone());
                node = *prev;
            }
            path.reverse();
            return Some(path);
        }
        if let Some(edges) = adj.get(&curr) {
            for edge in edges {
                if !visited[edge.to as usize] {
                    visited[edge.to as usize] = true;
                    parent.insert(edge.to, (curr, edge.clone()));
                    q.push_back(edge.to);
                }
            }
        }
    }
    None
}

/// Tìm waypoint trên map hiện tại dẫn tới `next_map_id`.
pub fn find_waypoint_for_map<'a>(
    waypoints: &'a [MapWaypointEntry],
    next_map_id: u8,
) -> Option<&'a MapWaypointEntry> {
    let target_name = map_key(map_name_by_id(next_map_id));
    if target_name.is_empty() {
        return None;
    }
    find_waypoint_by_names(waypoints, &[target_name.as_str()])
}

/// Tìm waypoint theo danh sách tên chuẩn hóa (ưu tiên khớp chính xác, sau đó khớp chứa).
pub fn find_waypoint_by_names<'a>(
    waypoints: &'a [MapWaypointEntry],
    needles: &[&str],
) -> Option<&'a MapWaypointEntry> {
    for &needle in needles {
        let needle_key = map_key(needle);
        if needle_key.is_empty() {
            continue;
        }
        if let Some(wp) = waypoints.iter().find(|w| map_key(&w.name) == needle_key) {
            return Some(wp);
        }
    }
    for &needle in needles {
        let needle_key = map_key(needle);
        if needle_key.is_empty() {
            continue;
        }
        if let Some(wp) = waypoints.iter().find(|w| {
            let wn = map_key(&w.name);
            !wn.is_empty() && (wn.contains(&needle_key) || needle_key.contains(&wn))
        }) {
            return Some(wp);
        }
    }
    None
}

/// Tuyến farm đặc biệt theo tên map (không phụ thuộc cứng vào ID map custom của server).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomFarmRoute {
    /// Làng Aru* (0) -> waypoint Atula -> waypoint Cổ Mộ 1
    CoMo1,
    /// Đảo Kamê* (5) -> NPC Quy Lão (13, idx 3) -> Lãnh địa bang hội -> NPC 47 (idx 0) -> Tây thánh địa
    TayThanhDia,
}

pub fn detect_custom_route(target_map_id: u8, target_map_name: &str) -> Option<CustomFarmRoute> {
    let key = map_key(target_map_name);
    if !key.is_empty() {
        if key == "co mo 1" || key.contains("co mo 1") {
            return Some(CustomFarmRoute::CoMo1);
        }
        if key == "tay thanh dia" || key.contains("tay thanh dia") {
            return Some(CustomFarmRoute::TayThanhDia);
        }
        return None;
    }
    if target_map_id == 156 {
        return Some(CustomFarmRoute::TayThanhDia);
    }
    None
}

pub fn is_at_target_map(
    target_map_id: u8,
    target_map_name: &str,
    current_map_id: u8,
    current_map_name: &str,
) -> bool {
    match detect_custom_route(target_map_id, target_map_name) {
        Some(CustomFarmRoute::CoMo1) => {
            let cur = map_key(current_map_name);
            if !cur.is_empty() {
                cur == "co mo 1" || cur.contains("co mo 1")
            } else {
                target_map_id != 0 && target_map_id != 255 && current_map_id == target_map_id
            }
        }
        Some(CustomFarmRoute::TayThanhDia) => {
            let cur = map_key(current_map_name);
            if !cur.is_empty() {
                cur == "tay thanh dia" || cur.contains("tay thanh dia")
            } else {
                current_map_id == target_map_id
            }
        }
        None => current_map_id == target_map_id,
    }
}

fn find_capsule_index_by_names(entries: &[CapsuleDestination], needles: &[&str]) -> Option<u8> {
    for &needle in needles {
        let needle_key = map_key(needle);
        if needle_key.is_empty() {
            continue;
        }
        if let Some((idx, _)) = entries.iter().enumerate().find(|(_, dest)| {
            let raw = map_key(&dest.map_name);
            let clean = raw
                .strip_prefix("ve cho cu:")
                .map(|s| strip_zone_tag(s.trim()))
                .unwrap_or(&raw);
            clean == needle_key
        }) {
            return u8::try_from(idx).ok();
        }
    }
    for &needle in needles {
        let needle_key = map_key(needle);
        if needle_key.is_empty() {
            continue;
        }
        if let Some((idx, _)) = entries.iter().enumerate().find(|(_, dest)| {
            let raw = map_key(&dest.map_name);
            let clean = raw
                .strip_prefix("ve cho cu:")
                .map(|s| strip_zone_tag(s.trim()))
                .unwrap_or(&raw);
            !clean.is_empty() && clean.contains(&needle_key)
        }) {
            return u8::try_from(idx).ok();
        }
    }
    None
}

// =========================================================================
// XMAP NAVIGATOR STATE MACHINE
// =========================================================================

const CAPSULE_WAIT_MS: u64 = 4_000;
const HOP_WAIT_MS: u64 = 2_500;
const MAX_STUCK_RETRIES: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
enum NavPhase {
    Idle,
    WaitCapsuleList { since: u64 },
    WaitMapChange {
        expected_map: Option<u8>,
        from_map: u8,
        since: u64,
    },
    Blocked(String),
}

#[derive(Debug, Clone)]
pub struct XmapNavigator {
    pub target_map_id: u8,
    pub target_map_name: String,
    phase: NavPhase,
    path: Vec<MapEdge>,
    used_capsule_probe: bool,
    hop_retries: u8,
}

#[derive(Debug, Default)]
pub struct XmapStep {
    pub packets: Vec<Message>,
    pub log: Option<String>,
    pub status_label: String,
    pub arrived: bool,
    pub blocked: bool,
}

impl XmapNavigator {
    pub fn new(target_map_id: u8) -> Self {
        Self::new_with_name(target_map_id, "")
    }

    pub fn new_with_name(target_map_id: u8, target_map_name: impl Into<String>) -> Self {
        Self {
            target_map_id,
            target_map_name: target_map_name.into(),
            phase: NavPhase::Idle,
            path: Vec::new(),
            used_capsule_probe: false,
            hop_retries: 0,
        }
    }

    pub fn reset(&mut self, target_map_id: u8) {
        self.reset_with_name(target_map_id, "");
    }

    pub fn reset_with_name(&mut self, target_map_id: u8, target_map_name: impl Into<String>) {
        self.target_map_id = target_map_id;
        self.target_map_name = target_map_name.into();
        self.phase = NavPhase::Idle;
        self.path.clear();
        self.used_capsule_probe = false;
        self.hop_retries = 0;
    }

    pub fn is_arrived(&self, current_map_id: u8, current_map_name: &str) -> bool {
        is_at_target_map(
            self.target_map_id,
            &self.target_map_name,
            current_map_id,
            current_map_name,
        )
    }

    fn target_label(&self) -> String {
        if !self.target_map_name.trim().is_empty() {
            if self.target_map_id == 255 {
                self.target_map_name.trim().to_string()
            } else {
                format!("{} (ID {})", self.target_map_name.trim(), self.target_map_id)
            }
        } else {
            let known = map_name_by_id(self.target_map_id);
            if !known.is_empty() {
                format!("{known} (ID {})", self.target_map_id)
            } else {
                format!("map {}", self.target_map_id)
            }
        }
    }

    pub fn on_map_changed(&mut self, new_map_id: u8) {
        self.on_map_changed_named(new_map_id, "");
    }

    pub fn on_map_changed_named(&mut self, new_map_id: u8, new_map_name: &str) {
        if self.is_arrived(new_map_id, new_map_name) {
            self.phase = NavPhase::Idle;
            self.path.clear();
            self.used_capsule_probe = false;
            self.hop_retries = 0;
            return;
        }
        match self.phase {
            NavPhase::WaitMapChange {
                expected_map: Some(expected),
                ..
            } if new_map_id == expected => {
                if !self.path.is_empty() && self.path[0].to == new_map_id {
                    self.path.remove(0);
                }
                self.phase = NavPhase::Idle;
                self.hop_retries = 0;
                return;
            }
            NavPhase::WaitMapChange {
                expected_map: None,
                from_map,
                ..
            } if new_map_id != from_map => {
                self.phase = NavPhase::Idle;
                self.path.clear();
                self.hop_retries = 0;
                return;
            }
            _ => {}
        }
        // Chuyển sang map ngoài dự kiến (vd: chết về nhà) -> tính lại & mở lại Capsule từ đầu
        self.phase = NavPhase::Idle;
        self.path.clear();
        self.used_capsule_probe = false;
        self.hop_retries = 0;
    }

    pub fn on_capsule_list(
        &mut self,
        now: u64,
        current_map_id: u8,
        entries: &[CapsuleDestination],
    ) -> XmapStep {
        self.on_capsule_list_named(now, current_map_id, "", entries)
    }

    pub fn on_capsule_list_named(
        &mut self,
        now: u64,
        current_map_id: u8,
        current_map_name: &str,
        entries: &[CapsuleDestination],
    ) -> XmapStep {
        if !matches!(self.phase, NavPhase::WaitCapsuleList { .. }) {
            return XmapStep::default();
        }
        self.used_capsule_probe = true;

        let target_label = self.target_label();
        let anchor_map_id = match detect_custom_route(self.target_map_id, &self.target_map_name) {
            Some(CustomFarmRoute::CoMo1) => {
                if let Some(index) = find_capsule_index_by_names(entries, &["co mo 1"])
                    .or_else(|| find_capsule_index_by_names(entries, &["atula"]))
                {
                    let dest_name = entries
                        .get(index as usize)
                        .map(|d| d.map_name.as_str())
                        .unwrap_or("Cổ Mộ 1");
                    self.path.clear();
                    self.phase = NavPhase::WaitMapChange {
                        expected_map: None,
                        from_map: current_map_id,
                        since: now,
                    };
                    return XmapStep {
                        packets: vec![build_capsule_select(index)],
                        log: Some(format!(
                            "Xmap: bay Capsule tới '{dest_name}' -> đích {target_label}"
                        )),
                        status_label: format!("Bay Capsule -> {dest_name}"),
                        ..Default::default()
                    };
                }
                if current_map_id == 0 || map_key(current_map_name) == "lang aru" {
                    self.path.clear();
                    self.phase = NavPhase::Idle;
                    return XmapStep {
                        status_label: "Đã ở Làng Aru, đi qua cổng Atula...".into(),
                        ..Default::default()
                    };
                }
                0
            }
            Some(CustomFarmRoute::TayThanhDia) => {
                if let Some(index) = find_capsule_index_by_names(entries, &["tay thanh dia"])
                    .or_else(|| find_capsule_index_by_names(entries, &["lanh dia bang hoi"]))
                {
                    let dest_name = entries
                        .get(index as usize)
                        .map(|d| d.map_name.as_str())
                        .unwrap_or("Tây thánh địa");
                    self.path.clear();
                    self.phase = NavPhase::WaitMapChange {
                        expected_map: None,
                        from_map: current_map_id,
                        since: now,
                    };
                    return XmapStep {
                        packets: vec![build_capsule_select(index)],
                        log: Some(format!(
                            "Xmap: bay Capsule tới '{dest_name}' -> đích {target_label}"
                        )),
                        status_label: format!("Bay Capsule -> {dest_name}"),
                        ..Default::default()
                    };
                }
                if current_map_id == 5 || map_key(current_map_name) == "dao kame" {
                    self.path.clear();
                    self.phase = NavPhase::Idle;
                    return XmapStep {
                        status_label: "Đã ở Đảo Kamê, mở Quy Lão (13)...".into(),
                        ..Default::default()
                    };
                }
                5
            }
            None => self.target_map_id,
        };

        let Some(mut path) = find_shortest_path(current_map_id, anchor_map_id, Some(entries))
        else {
            let reason = format!(
                "Xmap: không tìm thấy đường từ map {current_map_id} tới {target_label}"
            );
            self.phase = NavPhase::Blocked(reason.clone());
            return XmapStep {
                log: Some(reason.clone()),
                status_label: reason,
                blocked: true,
                ..Default::default()
            };
        };

        if let Some(first) = path.first().cloned() {
            if let MapEdgeKind::Capsule { index } = first.kind {
                let target_name = map_name_by_id(first.to);
                let total_hops = path.len();
                self.path = path;
                self.phase = NavPhase::WaitMapChange {
                    expected_map: Some(first.to),
                    from_map: current_map_id,
                    since: now,
                };
                return XmapStep {
                    packets: vec![build_capsule_select(index)],
                    log: Some(format!(
                        "Xmap: bay Capsule tới {} (ID {}) [1/{total_hops}] -> đích {target_label}",
                        target_name, first.to
                    )),
                    status_label: format!("Bay Capsule -> {} ({})", target_name, first.to),
                    ..Default::default()
                };
            }
        }

        // Đường đi bộ ngắn hơn hoặc không dùng Capsule
        self.path = std::mem::take(&mut path);
        self.phase = NavPhase::Idle;
        XmapStep {
            status_label: format!("Xmap: tính xong đường ({} chặng)", self.path.len()),
            ..Default::default()
        }
    }

    fn step_waypoint_by_names(
        &mut self,
        now: u64,
        current_map_id: u8,
        waypoints: &[MapWaypointEntry],
        needles: &[&str],
        label: &str,
    ) -> XmapStep {
        if let Some(wp) = find_waypoint_by_names(waypoints, needles) {
            let (wx, wy) = wp.target_xy();
            let change_pkt = if wp.is_offline {
                build_get_map_offline()
            } else {
                build_request_change_map()
            };
            self.phase = NavPhase::WaitMapChange {
                expected_map: None,
                from_map: current_map_id,
                since: now,
            };
            XmapStep {
                packets: vec![build_char_move(wx, wy, false), change_pkt],
                log: Some(format!(
                    "Xmap: qua cổng '{}' tới {label}",
                    wp.name
                )),
                status_label: format!("Xmap -> {label}"),
                ..Default::default()
            }
        } else {
            self.hop_retries += 1;
            if self.hop_retries >= MAX_STUCK_RETRIES {
                let avail: Vec<&str> = waypoints.iter().map(|w| w.name.as_str()).collect();
                let reason = format!(
                    "Xmap: không tìm thấy cổng '{label}' trên map {current_map_id} (có: {avail:?})"
                );
                self.phase = NavPhase::Blocked(reason.clone());
                return XmapStep {
                    log: Some(reason.clone()),
                    status_label: reason,
                    blocked: true,
                    ..Default::default()
                };
            }
            XmapStep {
                status_label: format!("Xmap: chờ tải cổng tới {label}..."),
                ..Default::default()
            }
        }
    }

    fn step_npc_hop(
        &mut self,
        now: u64,
        current_map_id: u8,
        npcs: &[NpcEntry],
        npc_id: i16,
        selects: &[i8],
        label: &str,
    ) -> XmapStep {
        let mut pkts = Vec::with_capacity(2 + selects.len());
        if let Some(npc) = npcs.iter().find(|n| i16::from(n.template_id) == npc_id) {
            pkts.push(build_char_move(npc.x, npc.y, false));
        }
        pkts.push(build_open_menu(npc_id));
        for &sel in selects {
            pkts.push(build_confirm_menu(npc_id, sel));
        }
        self.phase = NavPhase::WaitMapChange {
            expected_map: None,
            from_map: current_map_id,
            since: now,
        };
        XmapStep {
            packets: pkts,
            log: Some(format!("Xmap: qua NPC {npc_id} -> {label}")),
            status_label: format!("Xmap NPC {npc_id} -> {label}"),
            ..Default::default()
        }
    }

    pub fn tick(
        &mut self,
        now: u64,
        current_map_id: u8,
        waypoints: &[MapWaypointEntry],
        npcs: &[NpcEntry],
        capsule_packet: Option<Message>,
    ) -> XmapStep {
        self.tick_named(now, current_map_id, "", waypoints, npcs, capsule_packet)
    }

    pub fn tick_named(
        &mut self,
        now: u64,
        current_map_id: u8,
        current_map_name: &str,
        waypoints: &[MapWaypointEntry],
        npcs: &[NpcEntry],
        capsule_packet: Option<Message>,
    ) -> XmapStep {
        let target_label = self.target_label();
        if self.is_arrived(current_map_id, current_map_name) {
            self.phase = NavPhase::Idle;
            self.path.clear();
            self.used_capsule_probe = false;
            self.hop_retries = 0;
            return XmapStep {
                arrived: true,
                status_label: format!("Đã ở map đích {target_label}"),
                ..Default::default()
            };
        }

        match &self.phase {
            NavPhase::Blocked(msg) => {
                return XmapStep {
                    blocked: true,
                    status_label: msg.clone(),
                    ..Default::default()
                };
            }
            NavPhase::WaitCapsuleList { since } if now.saturating_sub(*since) < CAPSULE_WAIT_MS => {
                return XmapStep {
                    status_label: format!("Đang mở Capsule về {target_label}..."),
                    ..Default::default()
                };
            }
            NavPhase::WaitMapChange {
                expected_map,
                since,
                ..
            } if now.saturating_sub(*since) < HOP_WAIT_MS => {
                let next_label = expected_map
                    .map(|id| format!("map {id}"))
                    .unwrap_or_else(|| target_label.clone());
                return XmapStep {
                    status_label: format!(
                        "Xmap: đang chuyển sang {next_label} (đích {target_label})..."
                    ),
                    ..Default::default()
                };
            }
            NavPhase::WaitCapsuleList { .. } => {
                // Hết thời gian chờ Capsule -> chuyển sang đi bộ Xmap
                self.used_capsule_probe = true;
                self.phase = NavPhase::Idle;
            }
            NavPhase::WaitMapChange { .. } => {
                self.hop_retries += 1;
                if self.hop_retries >= MAX_STUCK_RETRIES {
                    self.path.clear();
                    self.used_capsule_probe = false;
                    self.hop_retries = 0;
                }
                self.phase = NavPhase::Idle;
            }
            NavPhase::Idle => {}
        }

        // Xử lý trực tiếp các tuyến đặc biệt (Cổ Mộ 1, Tây thánh địa) theo tên map / NPC cố định
        let anchor_map_id = match detect_custom_route(self.target_map_id, &self.target_map_name) {
            Some(CustomFarmRoute::CoMo1) => {
                let cur_key = map_key(current_map_name);
                if cur_key.contains("atula") {
                    return self.step_waypoint_by_names(
                        now,
                        current_map_id,
                        waypoints,
                        &["co mo 1", "co mo"],
                        "Cổ Mộ 1",
                    );
                }
                if current_map_id == 0 || cur_key == "lang aru" {
                    return self.step_waypoint_by_names(
                        now,
                        current_map_id,
                        waypoints,
                        &["atula"],
                        "Atula",
                    );
                }
                0
            }
            Some(CustomFarmRoute::TayThanhDia) => {
                let cur_key = map_key(current_map_name);
                if current_map_id == 153
                    || cur_key.contains("lanh dia bang hoi")
                    || (cur_key.contains("lanh dia") && npcs.iter().any(|n| n.template_id == 47))
                {
                    return self.step_npc_hop(
                        now,
                        current_map_id,
                        npcs,
                        47,
                        &[0],
                        "Tây thánh địa",
                    );
                }
                if current_map_id == 5 || cur_key == "dao kame" {
                    return self.step_npc_hop(
                        now,
                        current_map_id,
                        npcs,
                        13,
                        &[3],
                        "Lãnh địa bang hội",
                    );
                }
                5
            }
            None => self.target_map_id,
        };

        // Bước 1: Nếu chưa mở Capsule và đang có Capsule trong hành trang -> mở để tìm điểm neo ngắn nhất
        if !self.used_capsule_probe && self.path.is_empty() {
            if let Some(pkt) = capsule_packet {
                self.phase = NavPhase::WaitCapsuleList { since: now };
                return XmapStep {
                    packets: vec![pkt],
                    log: Some(format!(
                        "Xmap: mở Capsule tìm đường ngắn nhất tới {target_label}"
                    )),
                    status_label: format!("Mở Capsule -> {target_label}"),
                    ..Default::default()
                };
            }
            self.used_capsule_probe = true;
        }

        // Bước 2: Nếu chưa có đường đi -> BFS thuần trên đồ thị Waypoint/NPC
        if self.path.is_empty() {
            let Some(path) = find_shortest_path(current_map_id, anchor_map_id, None) else {
                let reason = format!(
                    "Xmap: không tìm thấy đường từ map {current_map_id} tới {target_label}"
                );
                self.phase = NavPhase::Blocked(reason.clone());
                return XmapStep {
                    log: Some(reason.clone()),
                    status_label: reason,
                    blocked: true,
                    ..Default::default()
                };
            };
            self.path = path;
        }

        // Bước 3: Thực hiện chặng đầu tiên trong `self.path`
        let next = self.path[0].clone();
        let remaining = self.path.len();
        match next.kind {
            MapEdgeKind::Waypoint => {
                if let Some(wp) = find_waypoint_for_map(waypoints, next.to) {
                    let (wx, wy) = wp.target_xy();
                    let change_pkt = if wp.is_offline {
                        build_get_map_offline()
                    } else {
                        build_request_change_map()
                    };
                    self.phase = NavPhase::WaitMapChange {
                        expected_map: Some(next.to),
                        from_map: current_map_id,
                        since: now,
                    };
                    XmapStep {
                        packets: vec![build_char_move(wx, wy, false), change_pkt],
                        log: Some(format!(
                            "Xmap: qua cổng tới {} (ID {}, còn {remaining} chặng)",
                            map_name_by_id(next.to),
                            next.to
                        )),
                        status_label: format!(
                            "Xmap -> {} ({}) [còn {remaining}]",
                            map_name_by_id(next.to),
                            next.to
                        ),
                        ..Default::default()
                    }
                } else {
                    self.hop_retries += 1;
                    if self.hop_retries >= MAX_STUCK_RETRIES {
                        let reason = format!(
                            "Xmap: không tìm thấy cổng chuyển map tới {} (ID {}) trên map {current_map_id}",
                            map_name_by_id(next.to),
                            next.to
                        );
                        self.phase = NavPhase::Blocked(reason.clone());
                        return XmapStep {
                            log: Some(reason.clone()),
                            status_label: reason,
                            blocked: true,
                            ..Default::default()
                        };
                    }
                    XmapStep {
                        status_label: format!("Xmap: chờ tải cổng tới map {}...", next.to),
                        ..Default::default()
                    }
                }
            }
            MapEdgeKind::NpcMenu { npc_id, selects } => {
                let mut pkts = Vec::with_capacity(2 + selects.len());
                if let Some(npc) = npcs.iter().find(|n| n.template_id as i16 == npc_id) {
                    pkts.push(build_char_move(npc.x, npc.y, false));
                }
                pkts.push(build_open_menu(npc_id));
                for sel in selects {
                    pkts.push(build_confirm_menu(npc_id, sel));
                }
                self.phase = NavPhase::WaitMapChange {
                    expected_map: Some(next.to),
                    from_map: current_map_id,
                    since: now,
                };
                XmapStep {
                    packets: pkts,
                    log: Some(format!(
                        "Xmap: qua NPC {npc_id} tới {} (ID {}, còn {remaining} chặng)",
                        map_name_by_id(next.to),
                        next.to
                    )),
                    status_label: format!(
                        "Xmap NPC {npc_id} -> {} ({})",
                        map_name_by_id(next.to),
                        next.to
                    ),
                    ..Default::default()
                }
            }
            MapEdgeKind::Capsule { index } => {
                self.phase = NavPhase::WaitMapChange {
                    expected_map: Some(next.to),
                    from_map: current_map_id,
                    since: now,
                };
                XmapStep {
                    packets: vec![build_capsule_select(index)],
                    status_label: format!("Bay Capsule -> map {}", next.to),
                    ..Default::default()
                }
            }
        }
    }
}

/// Helper lấy gói dùng Capsule VIP (194) hoặc Capsule thường (193) từ hàm `use_item`.
pub fn pick_capsule_packet<F: Fn(i16) -> Option<Message>>(use_item: F) -> Option<Message> {
    use_item(ITEM_ID_CAPSULE_VIP).or_else(|| use_item(ITEM_ID_CAPSULE_NORMAL))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(name: &str, planet: &str) -> CapsuleDestination {
        CapsuleDestination {
            map_name: name.into(),
            planet_name: planet.into(),
        }
    }

    #[test]
    fn bfs_finds_direct_capsule_when_map_is_in_capsule() {
        let caps = vec![
            cap("Đảo Kamê", "Trái Đất"),
            cap("Thành phố Vegeta", "Xayda"),
            cap("Hang quỷ chim", "Nappa"),
        ];
        let path = find_shortest_path(5, 81, Some(&caps)).unwrap();
        assert_eq!(path.len(), 1);
        assert_eq!(path[0].to, 81);
        assert_eq!(path[0].kind, MapEdgeKind::Capsule { index: 2 });
    }

    #[test]
    fn bfs_uses_vegeta_capsule_then_npc_then_waypoints_to_nappa_map_81() {
        // Map 81 (Hang quỷ chim) không có trong Capsule -> phải bay Thành phố Vegeta (19) -> NPC 12 -> 68 -> xmap tới 81
        let caps = vec![
            cap("Đảo Kamê", "Trái Đất"),
            cap("Thành phố Vegeta", "Xayda"),
        ];
        let path = find_shortest_path(5, 81, Some(&caps)).unwrap();
        assert_eq!(path[0].to, 19);
        assert_eq!(path[0].kind, MapEdgeKind::Capsule { index: 1 });
        assert_eq!(path[1].to, 68);
        assert!(matches!(path[1].kind, MapEdgeKind::NpcMenu { npc_id: 12, .. }));
        assert_eq!(path.last().unwrap().to, 81);
        assert!(path.len() > 2);
    }

    #[test]
    fn bfs_handles_previous_location_entry_in_capsule() {
        let caps = vec![cap("Về chỗ cũ: Hang quỷ chim (khu 15)", "Nappa")];
        let path = find_shortest_path(21, 81, Some(&caps)).unwrap();
        assert_eq!(path.len(), 1);
        assert_eq!(path[0].to, 81);
        assert_eq!(path[0].kind, MapEdgeKind::Capsule { index: 0 });
    }

    #[test]
    fn navigator_advances_through_capsule_and_waypoint_steps() {
        let mut nav = XmapNavigator::new(69); // Vực cấm (kề 68)
        let step1 = nav.tick(100, 5, &[], &[], Some(build_open_menu(0)));
        assert_eq!(step1.packets.len(), 1);

        let caps = vec![cap("Thung lũng Nappa", "Nappa")];
        let step2 = nav.on_capsule_list(200, 5, &caps);
        assert_eq!(step2.packets.len(), 1);
        assert_eq!(step2.packets[0].cmd, -91);

        nav.on_map_changed(68);
        let wps = vec![MapWaypointEntry {
            min_x: 1180,
            min_y: 200,
            max_x: 1200,
            max_y: 336,
            is_enter: false,
            is_offline: false,
            name: "Vực cấm".into(),
        }];
        let step3 = nav.tick(500, 68, &wps, &[], None);
        assert_eq!(step3.packets.len(), 2);
        assert_eq!(step3.packets[0].cmd, -7);
        assert_eq!(step3.packets[1].cmd, -23);

        nav.on_map_changed(69);
        let step4 = nav.tick(800, 69, &[], &[], None);
        assert!(step4.arrived);
    }

    #[test]
    fn co_mo_1_route_flies_capsule_to_lang_aru_then_walks_atula_to_co_mo_1_without_known_ids() {
        let mut nav = XmapNavigator::new_with_name(255, "Cổ Mộ 1");

        // Trip 1: start at Home (22 Nhà Moori), open Capsule -> select Làng Aru (index 1)
        let s1 = nav.tick_named(100, 22, "Nhà Moori", &[], &[], Some(build_open_menu(0)));
        assert_eq!(s1.packets.len(), 1);
        let caps = vec![cap("Đảo Kamê", "Trái Đất"), cap("Làng Aru", "Trái Đất")];
        let s2 = nav.on_capsule_list_named(200, 22, "Nhà Moori", &caps);
        assert_eq!(s2.packets.len(), 1);
        assert_eq!(s2.packets[0].cmd, -91);
        assert_eq!(s2.packets[0].reader().read_u8().unwrap(), 1);

        // Arrived at Làng Aru (0) -> move + enter waypoint Atula
        nav.on_map_changed_named(0, "Làng Aru");
        let wps_aru = vec![MapWaypointEntry {
            min_x: 100,
            min_y: 200,
            max_x: 140,
            max_y: 336,
            is_enter: true,
            is_offline: false,
            name: "Atula".into(),
        }];
        let s3 = nav.tick_named(400, 0, "Làng Aru", &wps_aru, &[], None);
        assert_eq!(s3.packets.len(), 2);
        assert_eq!(s3.packets[0].cmd, -7);
        assert_eq!(s3.packets[1].cmd, -23);

        // Arrived at arbitrary server ID 184 ("Atula") -> move + enter waypoint Cổ Mộ 1
        nav.on_map_changed_named(184, "Atula");
        let wps_atula = vec![MapWaypointEntry {
            min_x: 500,
            min_y: 200,
            max_x: 560,
            max_y: 336,
            is_enter: true,
            is_offline: false,
            name: "Cổ Mộ 1".into(),
        }];
        let s4 = nav.tick_named(700, 184, "Atula", &wps_atula, &[], None);
        assert_eq!(s4.packets.len(), 2);
        assert_eq!(s4.packets[0].cmd, -7);
        assert_eq!(s4.packets[1].cmd, -23);

        // Arrived at arbitrary server ID 185 ("Cổ Mộ 1")
        nav.on_map_changed_named(185, "Cổ Mộ 1");
        assert!(nav.is_arrived(185, "Cổ Mộ 1"));
        assert!(nav.tick_named(900, 185, "Cổ Mộ 1", &[], &[], None).arrived);

        // Die and return Home (22) -> Capsule must be probed AGAIN on trip 2
        nav.on_map_changed_named(22, "Nhà Moori");
        let s5 = nav.tick_named(1_200, 22, "Nhà Moori", &[], &[], Some(build_open_menu(0)));
        assert_eq!(s5.packets.len(), 1);
    }

    #[test]
    fn tay_thanh_dia_route_flies_capsule_to_dao_kame_then_npc_13_index_3_then_npc_47_index_0() {
        let mut nav = XmapNavigator::new_with_name(156, "Tây thánh địa");

        // Start at Home (21 Nhà Gôhan) -> Capsule to Đảo Kamê (index 0)
        let s1 = nav.tick_named(100, 21, "Nhà Gôhan", &[], &[], Some(build_open_menu(0)));
        assert_eq!(s1.packets.len(), 1);
        let caps = vec![cap("Đảo Kamê", "Trái Đất")];
        let s2 = nav.on_capsule_list_named(200, 21, "Nhà Gôhan", &caps);
        assert_eq!(s2.packets.len(), 1);
        assert_eq!(s2.packets[0].cmd, -91);
        assert_eq!(s2.packets[0].reader().read_u8().unwrap(), 0);

        // At Đảo Kamê (5) -> move to NPC 13, openMenu(13), confirmMenu(13, 3)
        nav.on_map_changed_named(5, "Đảo Kamê");
        let npcs_kame = vec![NpcEntry {
            index: 0,
            status: 1,
            x: 300,
            y: 336,
            template_id: 13,
            avatar: 0,
        }];
        let s3 = nav.tick_named(400, 5, "Đảo Kamê", &[], &npcs_kame, None);
        assert_eq!(s3.packets.len(), 3);
        assert_eq!(s3.packets[0].cmd, -7);
        assert_eq!(s3.packets[1].cmd, 33);
        assert_eq!(s3.packets[1].reader().read_i16().unwrap(), 13);
        assert_eq!(s3.packets[2].cmd, 32);
        let mut r3 = s3.packets[2].reader();
        assert_eq!(r3.read_i16().unwrap(), 13);
        assert_eq!(r3.read_i8().unwrap(), 3);

        // At Lãnh địa bang hội (even with custom server ID 200) -> NPC 47, confirmMenu(47, 0)
        nav.on_map_changed_named(200, "Lãnh địa bang hội");
        let npcs_ldbh = vec![NpcEntry {
            index: 0,
            status: 1,
            x: 240,
            y: 336,
            template_id: 47,
            avatar: 0,
        }];
        let s4 = nav.tick_named(700, 200, "Lãnh địa bang hội", &[], &npcs_ldbh, None);
        assert_eq!(s4.packets.len(), 3);
        assert_eq!(s4.packets[0].cmd, -7);
        assert_eq!(s4.packets[1].cmd, 33);
        assert_eq!(s4.packets[1].reader().read_i16().unwrap(), 47);
        assert_eq!(s4.packets[2].cmd, 32);
        let mut r4 = s4.packets[2].reader();
        assert_eq!(r4.read_i16().unwrap(), 47);
        assert_eq!(r4.read_i8().unwrap(), 0);

        // Arrived at Tây thánh địa
        nav.on_map_changed_named(201, "Tây thánh địa");
        assert!(nav.is_arrived(201, "Tây thánh địa"));
        assert!(nav.tick_named(900, 201, "Tây thánh địa", &[], &[], None).arrived);
    }

    #[test]
    fn bfs_finds_tay_thanh_dia_via_npc_13_and_npc_47_by_standard_ids() {
        let path = find_shortest_path(5, 156, None).unwrap();
        assert_eq!(path.len(), 2);
        assert_eq!(path[0].to, 153);
        assert_eq!(
            path[0].kind,
            MapEdgeKind::NpcMenu {
                npc_id: 13,
                selects: vec![3],
            }
        );
        assert_eq!(path[1].to, 156);
        assert_eq!(
            path[1].kind,
            MapEdgeKind::NpcMenu {
                npc_id: 47,
                selects: vec![0],
            }
        );
    }
}
