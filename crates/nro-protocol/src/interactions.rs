//! NPC menus and shops, matching Controller.cs cases 32/-44 and ClientInput.
use crate::{ClientInputPacket, ItemOption, Message, NpcMenuPacket, NpcSayPacket, ProtocolError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemActionRequest {
    pub action: i8,
    pub where_loc: i8,
    pub slot: i8,
    pub info: String,
}

/// Controller -43 / Panel.itemRequest. Action 0 is not a discard confirmation.
pub fn parse_item_action(msg: &Message) -> Result<ItemActionRequest, ProtocolError> {
    let mut r = msg.reader();
    Ok(ItemActionRequest {
        action: r.read_i8()?,
        where_loc: r.read_i8()?,
        slot: r.read_i8()?,
        info: r.read_utf()?,
    })
}

/// Controller.cs -91: each destination has a map name and a planet label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapsuleDestination {
    pub map_name: String,
    pub planet_name: String,
}

pub fn parse_capsule_destinations(msg: &Message) -> Result<Vec<CapsuleDestination>, ProtocolError> {
    let mut r = msg.reader();
    let count = r.read_i8()?;
    if count < 0 {
        return Err(ProtocolError::InvalidPacket("Số map Capsule âm".into()));
    }
    let mut maps = Vec::with_capacity(count as usize);
    for _ in 0..count {
        maps.push(CapsuleDestination {
            map_name: r.read_utf()?,
            planet_name: r.read_utf()?,
        });
    }
    // Khớp `Controller.cs:583-592`: chỉ đọc đúng `count` cặp `(mapName, planetName)`
    // và bỏ qua các byte metadata phụ ở cuối gói `-91` do server gửi kèm.
    Ok(maps)
}

/// Service.requestMapSelect: the payload is a list index, never a map ID.
pub fn build_capsule_select(index: u8) -> Message {
    let mut w = crate::MsgWriter::new();
    w.write_u8(index);
    Message::from_writer(-91, w)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopItem {
    pub template_id: i16,
    pub item_id: Option<i16>,
    pub coin: i32,
    pub gold: i32,
    pub special_currency: Option<i32>,
    pub special_price: i32,
    pub quantity: i32,
    pub buy_type: i8,
    pub reason: String,
    pub power_required: i64,
    pub options: Vec<ItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopTab {
    pub name: String,
    pub max_pages: Option<u8>,
    pub items: Vec<Option<ShopItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopPacket {
    pub shop_type: i8,
    pub tabs: Vec<ShopTab>,
}

impl ShopPacket {
    pub fn find(&self, id: i32) -> Option<&ShopItem> {
        self.tabs
            .iter()
            .flat_map(|t| t.items.iter().flatten())
            .find(|item| i32::from(item.template_id) == id)
    }
}

pub fn parse_npc_menu(msg: &Message) -> Result<NpcMenuPacket, ProtocolError> {
    let mut r = msg.reader();
    let npc_id = r.read_i16()?;
    let say = r.read_utf()?;
    let count = r.read_u8()?;
    let mut options = Vec::with_capacity(count as usize);
    for _ in 0..count {
        options.push(r.read_utf()?);
    }
    Ok(NpcMenuPacket {
        npc_id,
        say,
        options,
    })
}

pub fn parse_npc_say(msg: &Message) -> Result<NpcSayPacket, ProtocolError> {
    let mut r = msg.reader();
    let npc_id = r.read_i16()?;
    let text = r.read_utf()?;
    Ok(NpcSayPacket { npc_id, text })
}

pub fn parse_ui_menu(msg: &Message, npc_id: i16) -> Result<NpcMenuPacket, ProtocolError> {
    let mut r = msg.reader();
    let mut options = vec![];
    while r.remaining() != 0 {
        options.push(r.read_utf()?);
    }
    Ok(NpcMenuPacket {
        npc_id,
        say: String::new(),
        options,
    })
}

pub fn parse_shop(msg: &Message) -> Result<ShopPacket, ProtocolError> {
    let mut r = msg.reader();
    let shop_type = r.read_i8()?;
    if !matches!(shop_type, 0 | 1 | 2 | 3 | 4 | 8) {
        return Err(ProtocolError::InvalidPacket(format!(
            "shop type chưa hỗ trợ: {shop_type}"
        )));
    }
    let count = r.read_u8()?;
    let mut tabs = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let name = r.read_utf()?;
        let max_pages = if shop_type == 2 {
            Some(r.read_u8()?)
        } else {
            None
        };
        let item_count = r.read_u8()?;
        let mut items = Vec::with_capacity(item_count as usize);
        for _ in 0..item_count {
            let template_id = r.read_i16()?;
            if template_id == -1 {
                items.push(None);
                continue;
            }
            let mut item = ShopItem {
                template_id,
                item_id: None,
                coin: 0,
                gold: 0,
                special_currency: None,
                special_price: 0,
                quantity: 0,
                buy_type: 3,
                reason: String::new(),
                power_required: 0,
                options: Vec::new(),
            };
            match shop_type {
                0 | 8 => {
                    item.coin = r.read_i32()?;
                    item.gold = r.read_i32()?;
                    item.buy_type = if item.coin > 0 { 0 } else { 1 };
                    if shop_type == 8 {
                        item.quantity = r.read_i32()?;
                    }
                }
                1 => item.power_required = r.read_i64()?,
                2 => {
                    item.item_id = Some(r.read_i16()?);
                    item.coin = r.read_i32()?;
                    item.gold = r.read_i32()?;
                    item.buy_type = r.read_i8()?;
                    item.quantity = r.read_i32()?;
                    let _is_me = r.read_i8()?;
                }
                3 => {
                    let raw_icon = r.read_u16()?;
                    item.special_currency = Some(if raw_icon == 65535 {
                        -1
                    } else {
                        i32::from(raw_icon)
                    });
                    item.special_price = r.read_i32()?;
                }
                4 => item.reason = r.read_utf()?,
                _ => unreachable!(),
            }
            let option_count = r.read_u8()?;
            for _ in 0..option_count {
                let id = r.read_i16()?;
                let param = r.read_i64()?;
                if id != -1 {
                    item.options.push(ItemOption { id, param });
                }
            }
            let _new_item = r.read_i8()?;
            if r.read_i8()? == 1 {
                for _ in 0..4 {
                    r.read_i16()?;
                }
            }
            items.push(Some(item));
        }
        tabs.push(ShopTab {
            name,
            max_pages,
            items,
        });
    }
    Ok(ShopPacket { shop_type, tabs })
}

/// Only reply automatically to a single quantity field. Password/name/forms
/// must never be answered by a purchase or exchange runner.
pub fn is_quantity_input(input: &ClientInputPacket) -> bool {
    input.field_names.len() == 1
        && [input.title.as_str(), input.field_names[0].as_str()]
            .iter()
            .any(|s| {
                let lower = s.to_lowercase();
                ["số lượng", "so luong", "quantity"]
                    .iter()
                    .any(|word| lower.contains(word))
            })
}
