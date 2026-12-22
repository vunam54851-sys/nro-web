//! Gói tin Boss / Săn Boss / Chiến đấu / Skill / Đồ rơi trên map.
//! Đối chiếu trực tiếp từng byte từ `DecompiledSource/Game1/Service.cs` và `Controller.cs`.

use serde::{Deserialize, Serialize};

use crate::{Message, MsgWriter, ProtocolError, DEFAULT_IS_READ_INT};

pub const ITEM_ID_BOSS_DETECTOR_NORMAL: i16 = 1296;
pub const ITEM_ID_BOSS_DETECTOR_VIP: i16 = 1728;
pub const ITEM_ID_CAPSULE_VIP: i16 = 194;
pub const ITEM_ID_CAPSULE_NORMAL: i16 = 193;

/// Các `template_id` đậu thần phổ biến (type == 6 trong NRO).
pub fn is_pean_item_id(template_id: i16) -> bool {
    matches!(
        template_id,
        13 | 60 | 61 | 62 | 63 | 64 | 65 | 352 | 523 | 595
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopBossEntry {
    pub index: usize,
    pub rank: i32,
    pub p_id: i32,
    pub head_id: i16,
    pub name: String,
    pub info: String,
    pub info2: String,
}

impl TopBossEntry {
    pub fn is_dead(&self) -> bool {
        let lower = self.info.to_lowercase();
        lower.contains("chết") || lower.contains("dead")
    }

    pub fn is_alive(&self) -> bool {
        !self.is_dead() && self.info.to_lowercase().contains("hp:")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopListPacket {
    pub type_top: i8,
    pub top_name: String,
    pub entries: Vec<TopBossEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCharEntry {
    pub char_id: i32,
    pub clan_id: i32,
    pub name: String,
    pub hp: i64,
    pub hp_full: i64,
    pub x: i16,
    pub y: i16,
    pub type_pk: i8,
    pub is_dead: bool,
    pub is_invisible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapItemEntry {
    pub item_map_id: i16,
    pub template_id: i16,
    pub x: i16,
    pub y: i16,
    pub player_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerMoveUpdate {
    pub char_id: i32,
    pub x: i16,
    pub y: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharDamageUpdate {
    pub attacker_id: i32,
    pub target_char_id: i32,
    pub damage: i64,
    pub is_die: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMapPacket {
    pub char_id: i32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharHpSync {
    pub char_id: i32,
    pub hp: i64,
    pub hp_full: Option<i64>,
    pub x: Option<i16>,
    pub y: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInfo {
    pub skill_id: i16,
    pub template_id: i8,
    pub name: String,
    pub point: i8,
    pub skill_type: i8,
    pub mana_use_type: i8,
    pub mana_use: i16,
    pub cool_down: i32,
    pub dx: i16,
    pub dy: i16,
}

impl SkillInfo {
    /// Khớp `SkillTemplate.isAttackSkill()` (type == 1).
    pub fn is_attack_skill(&self) -> bool {
        self.skill_type == 1
    }

    pub fn mana_needed(&self, mp_full: i32) -> i32 {
        match self.mana_use_type {
            2 => 1,
            1 => ((self.mana_use as i64) * (mp_full.max(0) as i64) / 100) as i32,
            _ => self.mana_use as i32,
        }
    }
}

// =========================================================================
// BUILDERS: Client -> Server (khớp `Service.cs`)
// =========================================================================

/// Gửi yêu cầu tải bảng skill template (`Service.updateSkill`, `-28` sub `7`).
pub fn build_request_update_skill() -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(7);
    Message::from_writer(-28, w)
}

/// Gửi chọn 1 dòng trong danh sách TOP / Boss (`Service.sendTop`, `-96`).
pub fn build_send_top(top_name: &str, selected: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_utf(top_name).write_i8(selected);
    Message::from_writer(-96, w)
}

/// Gửi thách đấu / dịch chuyển theo `pId` khi `typeTop == 0` (`Service.sendThachDau`, `-118`).
pub fn build_send_thach_dau(pid: i32) -> Message {
    let mut w = MsgWriter::new();
    w.write_i32(pid);
    Message::from_writer(-118, w)
}

/// Chọn skill đang sử dụng (`Service.selectSkill`, `34`).
pub fn build_select_skill(skill_template_id: i16) -> Message {
    let mut w = MsgWriter::new();
    w.write_i16(skill_template_id);
    Message::from_writer(34, w)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobHpUpdate {
    pub mob_id: u8,
    pub hp: i64,
    pub damage: i64,
    pub is_crit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobDieUpdate {
    pub mob_id: u8,
    pub damage: i64,
    pub is_crit: bool,
    pub drops: Vec<MapItemEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobLiveUpdate {
    pub mob_id: u8,
    pub sys: i8,
    pub level_boss: i8,
    pub hp: i64,
}

/// Tấn công 1 hoặc nhiều nhân vật/boss (`Service.sendPlayerAttack` nhánh `vChar.size() > 0`, `-60`).
pub fn build_attack_players(char_ids: &[i32], cdir: i8) -> Message {
    let mut w = MsgWriter::new();
    for &id in char_ids {
        w.write_i32(id);
    }
    w.write_i8(cdir);
    Message::from_writer(-60, w)
}

/// Tấn công 1 hoặc nhiều quái (`Service.sendPlayerAttack` nhánh `vMob.size() > 0`, `54`).
pub fn build_attack_mobs(mob_ids: &[u8], cdir: i8) -> Message {
    let mut w = MsgWriter::new();
    for &id in mob_ids {
        w.write_i8(id as i8);
    }
    w.write_i8(cdir);
    Message::from_writer(54, w)
}

/// Tương tác cây đậu thần ở nhà (`Service.magicTree`, `-34`, `1` = thu hoạch).
pub fn build_magic_tree(action: i8) -> Message {
    let mut w = MsgWriter::new();
    w.write_i8(action);
    Message::from_writer(-34, w)
}

// =========================================================================
// PARSERS: Server -> Client (khớp `Controller.cs`)
// =========================================================================

/// Giải mã gói `-96`: danh sách TOP / Boss (`Controller.cs:267-304`).
pub fn parse_top_list(msg: &Message) -> Result<TopListPacket, ProtocolError> {
    let mut r = msg.reader();
    let type_top = r.read_i8()?;
    let top_name = r.read_utf()?;
    let count = r.read_u16()? as usize;
    let mut entries = Vec::with_capacity(count.min(512));
    for idx in 0..count {
        let rank = r.read_i32()?;
        let p_id = r.read_i32()?;
        let head_id = r.read_i16()?;
        let _head_icon = r.read_i16()?;
        let _body = r.read_i16()?;
        let _leg = r.read_i16()?;
        let name = r.read_utf()?;
        let info = r.read_utf()?;
        let info2 = r.read_utf()?;
        entries.push(TopBossEntry {
            index: idx,
            rank,
            p_id,
            head_id,
            name,
            info,
            info2,
        });
    }
    Ok(TopListPacket {
        type_top,
        top_name,
        entries,
    })
}

/// Giải mã gói `-28` sub `7`: toàn bộ bảng skill từ server (`Controller.createSkill:4552-4605`).
pub fn parse_skill_catalog(msg: &Message) -> Result<Option<Vec<SkillInfo>>, ProtocolError> {
    let mut r = msg.reader();
    let sub = r.read_i8()?;
    if sub != 7 {
        return Ok(None);
    }
    let _vc_skill = r.read_i8()?;
    let opt_count = r.read_u8()? as usize;
    for _ in 0..opt_count {
        let _opt_name = r.read_utf()?;
    }
    let class_count = r.read_u8()? as usize;
    let mut skills = Vec::new();
    for _ in 0..class_count {
        let _class_name = r.read_utf()?;
        let tpl_count = r.read_u8()? as usize;
        for _ in 0..tpl_count {
            let template_id = r.read_i8()?;
            let name = r.read_utf()?;
            let _max_point = r.read_i8()?;
            let mana_use_type = r.read_i8()?;
            let skill_type = r.read_i8()?;
            let _icon_id = r.read_i16()?;
            let _dam_info = r.read_utf()?;
            let _desc = r.read_utf()?;
            let lvl_count = r.read_u8()? as usize;
            for _ in 0..lvl_count {
                let skill_id = r.read_i16()?;
                let point = r.read_i8()?;
                let _pow_require = r.read_i64()?;
                let mana_use = r.read_i16()?;
                let cool_down = r.read_i32()?;
                let dx = r.read_i16()?;
                let dy = r.read_i16()?;
                let _max_fight = r.read_i8()?;
                let _damage = r.read_i16()?;
                let _price = r.read_i16()?;
                let _more_info = r.read_utf()?;
                skills.push(SkillInfo {
                    skill_id,
                    template_id,
                    name: name.clone(),
                    point,
                    skill_type,
                    mana_use_type,
                    mana_use,
                    cool_down,
                    dx,
                    dy,
                });
            }
        }
    }
    Ok(Some(skills))
}

/// Giải mã gói `-5`: thêm nhân vật / boss vào map (`Controller.cs:4251-4268`, `readCharInfo:6145-6207`).
pub fn parse_player_add(msg: &Message) -> Result<MapCharEntry, ProtocolError> {
    let mut r = msg.reader();
    let char_id = r.read_i32()?;
    let clan_id = r.read_i32()?;
    let _level = r.read_i8()?;
    let is_invisible = r.read_bool()?;
    let type_pk = r.read_i8()?;
    let _class_id = r.read_i8()?;
    let _gender = r.read_i8()?;
    let _head = r.read_i16()?;
    let name = r.read_utf()?;
    let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    let hp_full = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    let _body = r.read_i16()?;
    let _leg = r.read_i16()?;
    let _bag = r.read_u8()?;
    let _unused = r.read_i8()?;
    let x = r.read_i16()?;
    let y = r.read_i16()?;
    Ok(MapCharEntry {
        char_id,
        clan_id,
        name,
        hp,
        hp_full,
        x,
        y,
        type_pk,
        is_dead: hp <= 0,
        is_invisible,
    })
}

/// Giải mã gói `-6`: xóa nhân vật / boss khỏi map (`Controller.cs:4229-4250`).
pub fn parse_player_remove(msg: &Message) -> Result<i32, ProtocolError> {
    msg.reader().read_i32()
}

/// Giải mã gói `-7`: nhân vật / boss di chuyển (`Controller.cs:4201-4228`).
pub fn parse_player_move(msg: &Message) -> Result<PlayerMoveUpdate, ProtocolError> {
    let mut r = msg.reader();
    let char_id = r.read_i32()?;
    let x = r.read_i16()?;
    let y = r.read_i16()?;
    Ok(PlayerMoveUpdate { char_id, x, y })
}

/// Giải mã gói `-60`: đòn đánh giữa nhân vật/boss để cập nhật sát thương & trạng thái chết (`Controller.cs:1574-1697`).
pub fn parse_player_attack_damage(
    msg: &Message,
    my_char_id: i32,
) -> Result<Option<CharDamageUpdate>, ProtocolError> {
    let mut r = msg.reader();
    let attacker_id = r.read_i32()?;
    let mut last_target = -1;
    if attacker_id != my_char_id {
        let _skill_idx = r.read_u8()?;
        let count = r.read_i8()?;
        if count > 0 {
            for _ in 0..count {
                last_target = r.read_i32()?;
            }
        }
    } else {
        let _b1 = r.read_i8()?;
        let _b2 = r.read_i8()?;
        let _b3 = r.read_i8()?;
        last_target = r.read_i32()?;
    }
    if r.remaining() < 2 {
        return Ok(None);
    }
    let has_damage = r.read_i8()?;
    if has_damage != 1 {
        return Ok(None);
    }
    let _hurt_type = r.read_i8()?;
    let damage = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    let is_die = r.read_bool()?;
    let _is_crit = r.read_bool().ok();
    Ok(Some(CharDamageUpdate {
        attacker_id,
        target_char_id: last_target,
        damage,
        is_die,
    }))
}

/// Giải mã gói `44`: bong bóng chat map trên đầu nhân vật / boss (`Controller.cs:4450`).
pub fn parse_chat_map(msg: &Message) -> Result<ChatMapPacket, ProtocolError> {
    let mut r = msg.reader();
    let char_id = r.read_i32()?;
    let text = r.read_utf()?;
    Ok(ChatMapPacket { char_id, text })
}

/// Giải mã các sub-command `-30` (sub `9..=15`): đồng bộ HP của nhân vật / boss khác (`Controller.cs:5841-6112`).
pub fn parse_sub_command_other_char_hp(msg: &Message) -> Result<Option<CharHpSync>, ProtocolError> {
    let mut r = msg.reader();
    let sub = r.read_i8()?;
    match sub {
        9 | 10 | 11 | 12 | 13 => {
            let char_id = r.read_i32()?;
            let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
            let hp_full = r.read_long_compat(DEFAULT_IS_READ_INT)?;
            Ok(Some(CharHpSync {
                char_id,
                hp,
                hp_full: Some(hp_full),
                x: None,
                y: None,
            }))
        }
        14 => {
            let char_id = r.read_i32()?;
            let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
            let _eff = r.read_i8()?;
            let hp_full = r.read_long_compat(DEFAULT_IS_READ_INT).ok();
            Ok(Some(CharHpSync {
                char_id,
                hp,
                hp_full,
                x: None,
                y: None,
            }))
        }
        15 => {
            let char_id = r.read_i32()?;
            let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
            let hp_full = r.read_long_compat(DEFAULT_IS_READ_INT)?;
            let x = r.read_i16()?;
            let y = r.read_i16()?;
            Ok(Some(CharHpSync {
                char_id,
                hp,
                hp_full: Some(hp_full),
                x: Some(x),
                y: Some(y),
            }))
        }
        _ => Ok(None),
    }
}

/// Giải mã gói `-30` sub `35` (`CHANGE_TYPE_PK`): server đổi `cTypePk` của nhân vật / boss trong map (`Controller.cs:5983-6019`).
pub fn parse_sub_command_type_pk(msg: &Message) -> Result<Option<(i32, i8)>, ProtocolError> {
    let mut r = msg.reader();
    if r.read_i8()? != 35 {
        return Ok(None);
    }
    let char_id = r.read_i32()?;
    let type_pk = r.read_i8()?;
    Ok(Some((char_id, type_pk)))
}

/// Giải mã gói `68`: vật phẩm mới rơi ra trên map (`Controller.cs:3723-3738`).
pub fn parse_item_map_add(msg: &Message) -> Result<MapItemEntry, ProtocolError> {
    let mut r = msg.reader();
    let item_map_id = r.read_i16()?;
    let template_id = r.read_i16()?;
    let x = r.read_i16()?;
    let y = r.read_i16()?;
    let player_id = r.read_i32()?;
    if player_id == -2 {
        let _ = r.read_i16();
    }
    Ok(MapItemEntry {
        item_map_id,
        template_id,
        x,
        y,
        player_id,
    })
}

/// Giải mã gói `-14`: vật phẩm rơi ra từ nhân vật (`Controller.cs:2954-2960`).
pub fn parse_item_map_drop_from_char(msg: &Message) -> Result<MapItemEntry, ProtocolError> {
    let mut r = msg.reader();
    let player_id = r.read_i32()?;
    let item_map_id = r.read_i16()?;
    let template_id = r.read_i16()?;
    let x = r.read_i16()?;
    let y = r.read_i16()?;
    Ok(MapItemEntry {
        item_map_id,
        template_id,
        x,
        y,
        player_id,
    })
}

/// Giải mã gói `-21` / `-20` / `-19`: vật phẩm trên map bị xóa hoặc đã được nhặt.
pub fn parse_item_map_id(msg: &Message) -> Result<i16, ProtocolError> {
    msg.reader().read_i16()
}

/// Giải mã gói `-30` sub `4`: cập nhật xu/lượng/HP/MP bản thân (`Controller.cs:6077-6086`).
pub fn parse_sub_command_me_vitals(
    msg: &Message,
) -> Result<Option<(i64, i32, i32, i32, i32)>, ProtocolError> {
    let mut r = msg.reader();
    if r.read_i8()? != 4 {
        return Ok(None);
    }
    let xu = r.read_i64()?;
    let luong = r.read_i32()?;
    let hp = r.read_long_compat(DEFAULT_IS_READ_INT)? as i32;
    let mp = r.read_long_compat(DEFAULT_IS_READ_INT)? as i32;
    let luong_khoa = r.read_i32()?;
    Ok(Some((xu, luong, hp, mp, luong_khoa)))
}

/// Giải mã gói `-30` sub `6`: cập nhật MP bản thân (`Controller.cs:5778-5804`).
pub fn parse_sub_command_mp(msg: &Message) -> Result<Option<i32>, ProtocolError> {
    let mut r = msg.reader();
    if r.read_i8()? != 6 {
        return Ok(None);
    }
    let mp = r.read_long_compat(DEFAULT_IS_READ_INT)?.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    Ok(Some(mp))
}

/// Giải mã gói `-30` sub `2`: cập nhật danh sách skill bản thân (`Controller.cs:5730-5754`).
pub fn parse_sub_command_me_load_skill(msg: &Message) -> Result<Option<Vec<i16>>, ProtocolError> {
    let mut r = msg.reader();
    if r.read_i8()? != 2 {
        return Ok(None);
    }
    let count = r.read_u8()? as usize;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        ids.push(r.read_i16()?);
    }
    Ok(Some(ids))
}

/// Giải mã gói `-9`: quái trúng đòn & cập nhật HP (`Controller.cs:4152-4195`).
pub fn parse_mob_hp(msg: &Message) -> Result<MobHpUpdate, ProtocolError> {
    let mut r = msg.reader();
    let mob_id = r.read_u8()?;
    let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    let damage = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    let is_crit = r.read_bool().unwrap_or(false);
    Ok(MobHpUpdate {
        mob_id,
        hp,
        damage,
        is_crit,
    })
}

/// Giải mã gói `-12`: quái chết & vật phẩm rơi ra từ quái (`Controller.cs:4034-4077`).
pub fn parse_mob_die(msg: &Message) -> Result<MobDieUpdate, ProtocolError> {
    let mut r = msg.reader();
    let mob_id = r.read_u8()?;
    let damage = r.read_long_compat(DEFAULT_IS_READ_INT).unwrap_or(0);
    let is_crit = r.read_bool().unwrap_or(false);
    let mut drops = Vec::new();
    if let Ok(count) = r.read_i8() {
        for _ in 0..(count.max(0) as usize) {
            if let (Ok(item_map_id), Ok(template_id), Ok(x), Ok(y), Ok(player_id)) = (
                r.read_i16(),
                r.read_i16(),
                r.read_i16(),
                r.read_i16(),
                r.read_i32(),
            ) {
                drops.push(MapItemEntry {
                    item_map_id,
                    template_id,
                    x,
                    y,
                    player_id,
                });
            } else {
                break;
            }
        }
    }
    Ok(MobDieUpdate {
        mob_id,
        damage,
        is_crit,
        drops,
    })
}

/// Giải mã gói `-13`: quái hồi sinh (`Controller.cs:4007-4033`).
pub fn parse_mob_live(msg: &Message) -> Result<MobLiveUpdate, ProtocolError> {
    let mut r = msg.reader();
    let mob_id = r.read_u8()?;
    let sys = r.read_i8()?;
    let level_boss = r.read_i8()?;
    let hp = r.read_long_compat(DEFAULT_IS_READ_INT)?;
    Ok(MobLiveUpdate {
        mob_id,
        sys,
        level_boss,
        hp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_top_list_matches_boss_detector() {
        let mut w = MsgWriter::new();
        w.write_i8(1).write_utf("Boss VIP").write_i16(2);
        w.write_i32(1)
            .write_i32(101)
            .write_i16(10)
            .write_i16(11)
            .write_i16(12)
            .write_i16(13)
            .write_utf("Fide Đại Đế")
            .write_utf("HP: 500.000.000")
            .write_utf("Map X - Khu 2");
        w.write_i32(2)
            .write_i32(102)
            .write_i16(20)
            .write_i16(21)
            .write_i16(22)
            .write_i16(23)
            .write_utf("Xên Bọ Hung")
            .write_utf("Đã chết")
            .write_utf("Chờ hồi sinh");
        let parsed = parse_top_list(&Message::from_writer(-96, w)).unwrap();
        assert_eq!(parsed.type_top, 1);
        assert_eq!(parsed.top_name, "Boss VIP");
        assert_eq!(parsed.entries.len(), 2);
        assert!(parsed.entries[0].is_alive());
        assert!(parsed.entries[1].is_dead());
        assert!(!parsed.entries[1].is_alive());
    }

    #[test]
    fn parse_skill_catalog_matches_create_skill() {
        let mut w = MsgWriter::new();
        w.write_i8(7) // sub
            .write_i8(1) // vcSkill
            .write_u8(1) // 1 option template
            .write_utf("Sát thương")
            .write_u8(1) // 1 class
            .write_utf("Trái Đất")
            .write_u8(1) // 1 skill template
            .write_i8(0) // template_id
            .write_utf("Đấm Dragon")
            .write_i8(7) // maxPoint
            .write_i8(0) // manaUseType
            .write_i8(1) // type (attack)
            .write_i16(540) // iconId
            .write_utf("100%") // damInfo
            .write_utf("Đấm cơ bản") // desc
            .write_u8(1) // 1 level
            .write_i16(100) // skillId
            .write_i8(7) // point
            .write_i64(1000) // powRequire
            .write_i16(50) // manaUse
            .write_i32(400) // coolDown
            .write_i16(60) // dx
            .write_i16(40) // dy
            .write_i8(1) // maxFight
            .write_i16(100) // damage
            .write_i16(0) // price
            .write_utf(""); // moreInfo
        let list = parse_skill_catalog(&Message::from_writer(-28, w))
            .unwrap()
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].skill_id, 100);
        assert_eq!(list[0].template_id, 0);
        assert_eq!(list[0].name, "Đấm Dragon");
        assert_eq!(list[0].cool_down, 400);
        assert!(list[0].is_attack_skill());
    }

    #[test]
    fn parse_player_add_and_attack_damage() {
        let mut w = MsgWriter::new();
        w.write_i32(-500) // boss char_id < 0
            .write_i32(-1)
            .write_i8(1)
            .write_bool(false)
            .write_i8(5) // cTypePk == 5 (boss)
            .write_i8(0)
            .write_i8(0)
            .write_i16(100)
            .write_utf("Broly")
            .write_i32(1_000_000)
            .write_i32(1_000_000)
            .write_i16(101)
            .write_i16(102)
            .write_u8(0)
            .write_i8(0)
            .write_i16(420)
            .write_i16(336);
        let c = parse_player_add(&Message::from_writer(-5, w)).unwrap();
        assert_eq!(c.char_id, -500);
        assert_eq!(c.name, "Broly");
        assert_eq!(c.type_pk, 5);
        assert_eq!(c.hp, 1_000_000);
        assert_eq!((c.x, c.y), (420, 336));

        let mut wa = MsgWriter::new();
        wa.write_i32(1234) // my_char_id
            .write_i8(0)
            .write_i8(0)
            .write_i8(0)
            .write_i32(-500)
            .write_i8(1) // has damage
            .write_i8(0) // b28
            .write_i32(250_000)
            .write_bool(false)
            .write_bool(true);
        let dmg = parse_player_attack_damage(&Message::from_writer(-60, wa), 1234)
            .unwrap()
            .unwrap();
        assert_eq!(dmg.attacker_id, 1234);
        assert_eq!(dmg.target_char_id, -500);
        assert_eq!(dmg.damage, 250_000);
        assert!(!dmg.is_die);

        let mut wc = MsgWriter::new();
        wc.write_i32(1234)
            .write_utf("Đánh boss quá sớm! Ngừng đánh 5 giây rồi đánh lại");
        let chat = parse_chat_map(&Message::from_writer(44, wc)).unwrap();
        assert_eq!(chat.char_id, 1234);
        assert!(chat.text.contains("Đánh boss quá sớm"));
    }

    #[test]
    fn parse_other_hp_and_map_items() {
        let mut w9 = MsgWriter::new();
        w9.write_i8(9).write_i32(-500).write_i32(750_000).write_i32(1_000_000);
        let sync = parse_sub_command_other_char_hp(&Message::from_writer(-30, w9))
            .unwrap()
            .unwrap();
        assert_eq!(sync.char_id, -500);
        assert_eq!(sync.hp, 750_000);
        assert_eq!(sync.hp_full, Some(1_000_000));

        let mut wi = MsgWriter::new();
        wi.write_i16(42).write_i16(557).write_i16(300).write_i16(240).write_i32(-2).write_i16(10);
        let item = parse_item_map_add(&Message::from_writer(68, wi)).unwrap();
        assert_eq!(item.item_map_id, 42);
        assert_eq!(item.template_id, 557);
        assert_eq!((item.x, item.y), (300, 240));
    }

    #[test]
    fn combat_packet_builders_match_service_cs() {
        let top = build_send_top("Boss", 3);
        assert_eq!(top.cmd, -96);
        let mut r = top.reader();
        assert_eq!(r.read_utf().unwrap(), "Boss");
        assert_eq!(r.read_i8().unwrap(), 3);

        let atk = build_attack_players(&[-500], 1);
        assert_eq!(atk.cmd, -60);
        let mut ra = atk.reader();
        assert_eq!(ra.read_i32().unwrap(), -500);
        assert_eq!(ra.read_i8().unwrap(), 1);

        let pick = crate::build_pick_item(77);
        assert_eq!(pick.cmd, -20);
        assert_eq!(pick.reader().read_i16().unwrap(), 77);

        let sel = build_select_skill(17);
        assert_eq!(sel.cmd, 34);
        assert_eq!(sel.reader().read_i16().unwrap(), 17);

        let req_skill = build_request_update_skill();
        assert_eq!(req_skill.cmd, -28);
        assert_eq!(req_skill.reader().read_i8().unwrap(), 7);

        let magic = build_magic_tree(1);
        assert_eq!(magic.cmd, -34);
        assert_eq!(magic.reader().read_i8().unwrap(), 1);

        let mut w_pk = MsgWriter::new();
        w_pk.write_i8(35).write_i32(-500).write_i8(5);
        assert_eq!(
            parse_sub_command_type_pk(&Message::from_writer(-30, w_pk)).unwrap(),
            Some((-500, 5))
        );
        let mut w_other = MsgWriter::new();
        w_other.write_i8(4).write_i64(0);
        assert_eq!(
            parse_sub_command_type_pk(&Message::from_writer(-30, w_other)).unwrap(),
            None
        );
    }

    #[test]
    fn mob_combat_builders_and_parsers_match_game_client() {
        let atk = build_attack_mobs(&[2, 5], -1);
        assert_eq!(atk.cmd, 54);
        let mut r = atk.reader();
        assert_eq!(r.read_i8().unwrap(), 2);
        assert_eq!(r.read_i8().unwrap(), 5);
        assert_eq!(r.read_i8().unwrap(), -1);

        let mut whp = MsgWriter::new();
        whp.write_u8(3).write_i32(1).write_i32(179999).write_bool(true);
        let hp = parse_mob_hp(&Message::from_writer(-9, whp)).unwrap();
        assert_eq!(hp.mob_id, 3);
        assert_eq!(hp.hp, 1);
        assert_eq!(hp.damage, 179999);
        assert!(hp.is_crit);

        let mut wdie = MsgWriter::new();
        wdie.write_u8(3)
            .write_i32(1)
            .write_bool(false)
            .write_i8(1)
            .write_i16(99)
            .write_i16(1581)
            .write_i16(420)
            .write_i16(336)
            .write_i32(1841);
        let die = parse_mob_die(&Message::from_writer(-12, wdie)).unwrap();
        assert_eq!(die.mob_id, 3);
        assert_eq!(die.drops.len(), 1);
        assert_eq!(die.drops[0].item_map_id, 99);
        assert_eq!(die.drops[0].template_id, 1581);
        assert_eq!(die.drops[0].player_id, 1841);

        let mut wlive = MsgWriter::new();
        wlive.write_u8(3).write_i8(0).write_i8(0).write_i32(180000);
        let live = parse_mob_live(&Message::from_writer(-13, wlive)).unwrap();
        assert_eq!(live.mob_id, 3);
        assert_eq!(live.hp, 180000);
    }
}
