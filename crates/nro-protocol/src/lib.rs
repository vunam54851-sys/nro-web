//! Lớp giao thức mạng NRO đối chiếu trực tiếp từ `DecompiledSource/Game1/`
//! (`Session_ME.cs`, `Message.cs`, `myReader.cs`, `myWriter.cs`, `Service.cs`, `Controller.cs`).

pub mod cipher;
pub mod combat;
pub mod io;
pub mod interactions;
pub mod message;
pub mod packets;

pub use cipher::SessionCipher;
pub use combat::*;
pub use io::{MsgReader, MsgWriter};
pub use message::{encode_frame, encode_frame_into, is_big_command, read_frame_async, Message};
pub use packets::*;
pub use interactions::*;

/// ID vật phẩm mặc định cần theo dõi nổi bật trong hành trang (`arrItemBag`).
pub const ITEM_ID_RUONG_HONG_NGOC: i16 = 1581;
pub const ITEM_ID_PHIEU_GIAM_GIA: i16 = 459;

/// Bộ 7 viên Ngọc Rồng (1 sao .. 7 sao).
pub const ITEM_ID_NGOC_RONG_1_SAO: i16 = 14;
pub const ITEM_ID_NGOC_RONG_2_SAO: i16 = 15;
pub const ITEM_ID_NGOC_RONG_3_SAO: i16 = 16;
pub const ITEM_ID_NGOC_RONG_4_SAO: i16 = 17;
pub const ITEM_ID_NGOC_RONG_5_SAO: i16 = 18;
pub const ITEM_ID_NGOC_RONG_6_SAO: i16 = 19;
pub const ITEM_ID_NGOC_RONG_7_SAO: i16 = 20;
pub const DRAGON_BALL_ITEM_IDS: [i16; 7] = [
    ITEM_ID_NGOC_RONG_1_SAO,
    ITEM_ID_NGOC_RONG_2_SAO,
    ITEM_ID_NGOC_RONG_3_SAO,
    ITEM_ID_NGOC_RONG_4_SAO,
    ITEM_ID_NGOC_RONG_5_SAO,
    ITEM_ID_NGOC_RONG_6_SAO,
    ITEM_ID_NGOC_RONG_7_SAO,
];

/// Phiên bản client mặc định khớp với `GameMidlet.VERSION`.
pub const DEFAULT_CLIENT_VERSION: &str = "2.4.8";

/// Server `ModFunc.isReadInt = true` (một số trường `msg.readLong()` thực chất đọc 4-byte i32).
pub const DEFAULT_IS_READ_INT: bool = true;

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("lỗi I/O mạng: {0}")]
    Io(#[from] std::io::Error),
    #[error("thiếu byte khi đọc gói tin (cần {needed}, còn {remaining})")]
    UnexpectedEof { needed: usize, remaining: usize },
    #[error("chuỗi UTF-8 không hợp lệ: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
    #[error("gói tin không hợp lệ: {0}")]
    InvalidPacket(String),
}

#[cfg(test)]
mod interaction_tests;
