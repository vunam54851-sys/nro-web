//! Cấu trúc gói tin `Message` và phân khung TCP 2-byte / 3-byte theo `Session_ME.cs`.

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::{MsgReader, MsgWriter, ProtocolError, SessionCipher};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub cmd: i8,
    pub data: Vec<u8>,
}

impl Message {
    pub fn new(cmd: i8, data: Vec<u8>) -> Self {
        Self { cmd, data }
    }

    pub fn empty(cmd: i8) -> Self {
        Self {
            cmd,
            data: Vec::new(),
        }
    }

    pub fn from_writer(cmd: i8, writer: MsgWriter) -> Self {
        Self {
            cmd,
            data: writer.into_bytes(),
        }
    }

    pub fn reader(&self) -> MsgReader<'_> {
        MsgReader::new(&self.data)
    }
}

/// Các lệnh server dùng header độ dài 3 byte (`Session_ME.readMessage2`, dòng 182).
pub fn is_big_command(cmd: i8) -> bool {
    matches!(cmd, -32 | -66 | 11 | -67 | -74 | -87 | 66 | 12)
}

/// Đóng gói 1 `Message` thành byte truyền qua TCP (`Session_ME.doSendMessage`).
pub fn encode_frame(msg: &Message, cipher: &mut SessionCipher) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + msg.data.len());
    encode_frame_into(msg, cipher, &mut out);
    out
}

/// Append a frame to an existing transport buffer without changing the wire format.
pub fn encode_frame_into(msg: &Message, cipher: &mut SessionCipher, out: &mut Vec<u8>) {
    let len = msg.data.len();
    out.reserve(3 + len);

    if cipher.is_key_complete() {
        out.push(cipher.write_key(msg.cmd as u8));
        if len > 0 {
            out.push(cipher.write_key(((len >> 8) & 0xFF) as u8));
            out.push(cipher.write_key((len & 0xFF) as u8));
            for &b in &msg.data {
                out.push(cipher.write_key(b));
            }
        } else {
            out.push(cipher.write_key(0));
            out.push(cipher.write_key(0));
        }
    } else {
        out.push(msg.cmd as u8);
        // Trước khi có khóa (`-27`), `Session_ME.cs` ghi `dos.Write((ushort)len)` (little-endian 0 khi len=0).
        // Nếu có payload chưa mã hóa, viết big-endian u16 chuẩn.
        out.push(((len >> 8) & 0xFF) as u8);
        out.push((len & 0xFF) as u8);
        out.extend_from_slice(&msg.data);
    }
}

/// Đọc 1 `Message` hoàn chỉnh từ TCP stream (`Session_ME.readMessage` & `readMessage2`).
pub async fn read_frame_async<R: AsyncRead + Unpin>(
    reader: &mut R,
    cipher: &mut SessionCipher,
) -> Result<Message, ProtocolError> {
    let raw_cmd = reader.read_u8().await?;
    let cmd = if cipher.is_key_complete() {
        cipher.read_key(raw_cmd) as i8
    } else {
        raw_cmd as i8
    };

    let payload_len = if is_big_command(cmd) {
        let mut h = [0u8; 3];
        reader.read_exact(&mut h).await?;
        let n0 = (cipher.read_key(h[0]) as i8 as i32) + 128;
        let n1 = (cipher.read_key(h[1]) as i8 as i32) + 128;
        let n2 = (cipher.read_key(h[2]) as i8 as i32) + 128;
        let total = ((n2 * 256 + n1) * 256 + n0) as isize;
        if total < 0 || total > 32 * 1024 * 1024 {
            return Err(ProtocolError::InvalidPacket(format!(
                "độ dài gói lớn bất thường ({total}) cho cmd={cmd}"
            )));
        }
        total as usize
    } else {
        let mut h = [0u8; 2];
        reader.read_exact(&mut h).await?;
        if cipher.is_key_complete() {
            let hi = cipher.read_key(h[0]) as usize;
            let lo = cipher.read_key(h[1]) as usize;
            (hi << 8) | lo
        } else {
            u16::from_be_bytes(h) as usize
        }
    };

    let mut data = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut data).await?;
        if cipher.is_key_complete() {
            for b in &mut data {
                *b = cipher.read_key(*b);
            }
        }
    }

    Ok(Message::new(cmd, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[tokio::test]
    async fn frame_roundtrip_plain_and_encrypted() {
        let mut c_send = SessionCipher::new();
        let mut c_recv = SessionCipher::new();

        // Gói -27 chưa mã hóa
        let handshake = Message::empty(-27);
        let raw = encode_frame(&handshake, &mut c_send);
        assert_eq!(raw, vec![(-27i8) as u8, 0, 0]);
        let mut cursor = Cursor::new(raw);
        let decoded = read_frame_async(&mut cursor, &mut c_recv).await.unwrap();
        assert_eq!(decoded, handshake);

        // Sau khi bắt tay khóa XOR
        let key = [11u8, 22, 33, 44, 55];
        c_send.init_from_raw_key(&key);
        c_recv.init_from_raw_key(&key);

        let mut w = MsgWriter::new();
        w.write_utf("test_acc").write_i16(1581).write_i16(459);
        let msg = Message::from_writer(-36, w);

        let wire = encode_frame(&msg, &mut c_send);
        let mut cursor = Cursor::new(wire);
        let decoded = read_frame_async(&mut cursor, &mut c_recv).await.unwrap();
        assert_eq!(decoded, msg);
    }

    #[tokio::test]
    async fn append_frames_to_reused_buffer_and_read_coalesced_frames() {
        let mut writer = SessionCipher::new();
        let mut reader = SessionCipher::new();
        let key = [1, 2, 3, 4, 5];
        writer.init_from_raw_key(&key);
        reader.init_from_raw_key(&key);
        let first = Message::empty(9);
        let second = Message::new(10, vec![7, 8, 9, 10]);
        let mut wire = Vec::with_capacity(64);
        let initial_capacity = wire.capacity();
        encode_frame_into(&first, &mut writer, &mut wire);
        encode_frame_into(&second, &mut writer, &mut wire);
        assert_eq!(wire.len(), 10);
        assert_eq!(wire.capacity(), initial_capacity);
        let mut input = tokio::io::BufReader::new(Cursor::new(wire.as_slice()));
        assert_eq!(read_frame_async(&mut input, &mut reader).await.unwrap(), first);
        assert_eq!(read_frame_async(&mut input, &mut reader).await.unwrap(), second);
        wire.clear();
        encode_frame_into(&first, &mut writer, &mut wire);
        let mut input = Cursor::new(wire);
        assert_eq!(read_frame_async(&mut input, &mut reader).await.unwrap(), first);
    }

    #[tokio::test]
    async fn big_command_3byte_length_decoding() {
        let mut c_enc = SessionCipher::new();
        let mut c_dec = SessionCipher::new();
        let key = [7u8, 19, 101];
        c_enc.init_from_raw_key(&key);
        c_dec.init_from_raw_key(&key);

        let payload = vec![0xABu8; 300];
        let cmd: i8 = -87;
        assert!(is_big_command(cmd));

        let n0 = (payload.len() % 256) as i32 - 128;
        let n1 = ((payload.len() / 256) % 256) as i32 - 128;
        let n2 = (payload.len() / 65536) as i32 - 128;

        let mut wire = Vec::new();
        wire.push(c_enc.write_key(cmd as u8));
        wire.push(c_enc.write_key(n0 as i8 as u8));
        wire.push(c_enc.write_key(n1 as i8 as u8));
        wire.push(c_enc.write_key(n2 as i8 as u8));
        for &b in &payload {
            wire.push(c_enc.write_key(b));
        }

        let mut cursor = Cursor::new(wire);
        let decoded = read_frame_async(&mut cursor, &mut c_dec).await.unwrap();
        assert_eq!(decoded.cmd, -87);
        assert_eq!(decoded.data, payload);
    }
}
