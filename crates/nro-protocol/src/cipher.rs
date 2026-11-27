//! Bộ giải mã/mã hóa dòng XOR theo `Session_ME.cs` (`getKey`, `readKey`, `writeKey`).

#[derive(Debug, Clone, Default)]
pub struct SessionCipher {
    key: Vec<u8>,
    cur_r: usize,
    cur_w: usize,
    key_complete: bool,
}

impl SessionCipher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_key_complete(&self) -> bool {
        self.key_complete
    }

    pub fn reset(&mut self) {
        self.key.clear();
        self.cur_r = 0;
        self.cur_w = 0;
        self.key_complete = false;
    }

    /// Khởi tạo khóa XOR từ mảng byte thô trong gói `-27`:
    /// `key[j + 1] ^= key[j]` (khớp `Session_ME.cs:131-134`).
    pub fn init_from_raw_key(&mut self, raw_key: &[u8]) {
        let mut derived = raw_key.to_vec();
        for j in 0..derived.len().saturating_sub(1) {
            derived[j + 1] ^= derived[j];
        }
        self.key = derived;
        self.cur_r = 0;
        self.cur_w = 0;
        self.key_complete = !self.key.is_empty();
    }

    /// Giải mã 1 byte nhận từ server (`Session_ME.readKey`).
    pub fn read_key(&mut self, b: u8) -> u8 {
        if !self.key_complete || self.key.is_empty() {
            return b;
        }
        let k = self.key[self.cur_r];
        self.cur_r += 1;
        if self.cur_r >= self.key.len() {
            self.cur_r %= self.key.len();
        }
        k ^ b
    }

    /// Mã hóa 1 byte gửi lên server (`Session_ME.writeKey`).
    pub fn write_key(&mut self, b: u8) -> u8 {
        if !self.key_complete || self.key.is_empty() {
            return b;
        }
        let k = self.key[self.cur_w];
        self.cur_w += 1;
        if self.cur_w >= self.key.len() {
            self.cur_w %= self.key.len();
        }
        k ^ b
    }

    pub fn derived_key(&self) -> &[u8] {
        &self.key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_key_derivation_and_roundtrip() {
        let raw = [0x12u8, 0x34, 0x56, 0x78];
        let mut enc = SessionCipher::new();
        let mut dec = SessionCipher::new();
        enc.init_from_raw_key(&raw);
        dec.init_from_raw_key(&raw);

        // key[0]=0x12, key[1]=0x34^0x12=0x26, key[2]=0x56^0x26=0x70, key[3]=0x78^0x70=0x08
        assert_eq!(enc.derived_key(), &[0x12, 0x26, 0x70, 0x08]);

        let payload = b"Xin chao NRO 1581 459!";
        let encrypted: Vec<u8> = payload.iter().map(|&b| enc.write_key(b)).collect();
        assert_ne!(encrypted.as_slice(), payload);
        let decrypted: Vec<u8> = encrypted.iter().map(|&b| dec.read_key(b)).collect();
        assert_eq!(decrypted.as_slice(), payload);
    }
}
