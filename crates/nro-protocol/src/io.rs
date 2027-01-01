//! Bộ đọc/ghi nhị phân big-endian khớp `myReader.cs` và `myWriter.cs`.

use crate::ProtocolError;

#[derive(Debug, Clone)]
pub struct MsgReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> MsgReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        if self.remaining() < n {
            return Err(ProtocolError::UnexpectedEof {
                needed: n,
                remaining: self.remaining(),
            });
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    pub fn read_u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }

    pub fn read_i8(&mut self) -> Result<i8, ProtocolError> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_bool(&mut self) -> Result<bool, ProtocolError> {
        // Khớp `myReader.readBool()`: `readSByte() > 0`
        Ok(self.read_i8()? > 0)
    }

    pub fn read_i16(&mut self) -> Result<i16, ProtocolError> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    pub fn read_u16(&mut self) -> Result<u16, ProtocolError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn read_i32(&mut self) -> Result<i32, ProtocolError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_i64(&mut self) -> Result<i64, ProtocolError> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Khớp `Message.readLong()` phụ thuộc `ModFunc.isReadInt`.
    pub fn read_long_compat(&mut self, is_read_int: bool) -> Result<i64, ProtocolError> {
        if is_read_int {
            Ok(self.read_i32()? as i64)
        } else {
            self.read_i64()
        }
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<Vec<u8>, ProtocolError> {
        Ok(self.take(len)?.to_vec())
    }

    pub fn read_utf(&mut self) -> Result<String, ProtocolError> {
        let len = self.read_i16()?;
        if len < 0 {
            return Err(ProtocolError::InvalidPacket(format!(
                "độ dài chuỗi UTF âm: {len}"
            )));
        }
        let bytes = self.take(len as usize)?;
        // Khớp `myReader.cs:readStringUTF()` (`new UTF8Encoding().GetString(array)`):
        // thay thế byte UTF-8 lỗi bằng U+FFFD thay vì hủy toàn bộ gói tin.
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

#[derive(Debug, Clone, Default)]
pub struct MsgWriter {
    buf: Vec<u8>,
}

impl MsgWriter {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(64),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn write_u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }

    pub fn write_i8(&mut self, v: i8) -> &mut Self {
        self.buf.push(v as u8);
        self
    }

    pub fn write_bool(&mut self, v: bool) -> &mut Self {
        self.write_u8(if v { 1 } else { 0 })
    }

    pub fn write_i16(&mut self, v: i16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn write_u16(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn write_i32(&mut self, v: i32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn write_i64(&mut self, v: i64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(bytes);
        self
    }

    pub fn write_utf(&mut self, s: &str) -> &mut Self {
        let bytes = s.as_bytes();
        self.write_i16(bytes.len() as i16);
        self.write_bytes(bytes);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_writer_roundtrip_vietnamese() {
        let mut w = MsgWriter::new();
        w.write_i8(-36)
            .write_u8(200)
            .write_bool(true)
            .write_bool(false)
            .write_i16(1581)
            .write_i32(459_000)
            .write_i64(9_876_543_210)
            .write_utf("Rương Hồng Ngọc & Phiếu Giảm Giá");

        let bytes = w.into_bytes();
        let mut r = MsgReader::new(&bytes);
        assert_eq!(r.read_i8().unwrap(), -36);
        assert_eq!(r.read_u8().unwrap(), 200);
        assert!(r.read_bool().unwrap());
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.read_i16().unwrap(), 1581);
        assert_eq!(r.read_i32().unwrap(), 459_000);
        assert_eq!(r.read_i64().unwrap(), 9_876_543_210);
        assert_eq!(r.read_utf().unwrap(), "Rương Hồng Ngọc & Phiếu Giảm Giá");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn read_utf_decodes_invalid_utf8_lossily_like_csharp_client() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"OK ");
        raw.push(0xE1); // truncated UTF-8 byte
        raw.extend_from_slice(b" ");
        raw.push(0xFF); // invalid UTF-8 byte
        raw.extend_from_slice(b" end");

        let mut w = MsgWriter::new();
        w.write_i16(raw.len() as i16)
            .write_bytes(&raw)
            .write_i32(42);

        let bytes = w.into_bytes();
        let mut r = MsgReader::new(&bytes);
        let decoded = r.read_utf().unwrap();
        assert_eq!(decoded, "OK \u{FFFD} \u{FFFD} end");
        assert_eq!(r.read_i32().unwrap(), 42);
        assert_eq!(r.remaining(), 0);
    }
}
