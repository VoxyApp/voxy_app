use bytes::{Bytes, BytesMut};

/// Писатель Codec. Всегда выбирает минимальную форму.
///
/// Горячий путь: все методы `#[inline]`, а тег и данные записываются одним
/// `extend_from_slice` (одна проверка ёмкости, один memcpy константного размера),
/// а не отдельными `put_*`.
#[derive(Debug, Default)]
pub struct Writer {
    buf: BytesMut,
}

impl Writer {
    #[inline]
    pub fn new() -> Self {
        Self { buf: BytesMut::with_capacity(256) }
    }

    #[inline]
    pub fn with_capacity(n: usize) -> Self {
        Self { buf: BytesMut::with_capacity(n) }
    }

    /// Пишет в буфер вызывающего (его можно переиспользовать).
    #[inline]
    pub fn from_buf(buf: BytesMut) -> Self {
        Self { buf }
    }

    /// Очищает буфер, сохраняя ёмкость (для переиспользования без аллокаций).
    #[inline]
    pub fn clear(&mut self) {
        self.buf.clear();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    #[inline]
    pub fn into_bytes(self) -> Bytes {
        self.buf.freeze()
    }

    #[inline]
    pub fn into_buf(self) -> BytesMut {
        self.buf
    }

    #[inline(always)]
    fn put1(&mut self, a: u8) {
        self.buf.extend_from_slice(&[a]);
    }

    #[inline(always)]
    fn put2(&mut self, a: u8, b: u8) {
        self.buf.extend_from_slice(&[a, b]);
    }

    #[inline(always)]
    fn put3(&mut self, a: u8, b: [u8; 2]) {
        self.buf.extend_from_slice(&[a, b[0], b[1]]);
    }

    #[inline(always)]
    fn put5(&mut self, a: u8, b: [u8; 4]) {
        self.buf.extend_from_slice(&[a, b[0], b[1], b[2], b[3]]);
    }

    #[inline(always)]
    fn put9(&mut self, a: u8, b: [u8; 8]) {
        self.buf.extend_from_slice(&[a, b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    }

    #[inline]
    pub fn write_nil(&mut self) {
        self.put1(0xc0);
    }

    #[inline]
    pub fn write_bool(&mut self, v: bool) {
        self.put1(if v { 0xc3 } else { 0xc2 });
    }

    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        if v <= 0x7f {
            self.put1(v as u8);
        } else if v <= u64::from(u8::MAX) {
            self.put2(0xcc, v as u8);
        } else if v <= u64::from(u16::MAX) {
            self.put3(0xcd, (v as u16).to_be_bytes());
        } else if v <= u64::from(u32::MAX) {
            self.put5(0xce, (v as u32).to_be_bytes());
        } else {
            self.put9(0xcf, v.to_be_bytes());
        }
    }

    /// Неотрицательные пишутся как uint (как у `rmp`), отрицательные — минимальным int.
    #[inline]
    pub fn write_i64(&mut self, v: i64) {
        if v >= 0 {
            self.write_u64(v as u64);
        } else if v >= -32 {
            self.put1(v as i8 as u8);
        } else if v >= i64::from(i8::MIN) {
            self.put2(0xd0, v as i8 as u8);
        } else if v >= i64::from(i16::MIN) {
            self.put3(0xd1, (v as i16).to_be_bytes());
        } else if v >= i64::from(i32::MIN) {
            self.put5(0xd2, (v as i32).to_be_bytes());
        } else {
            self.put9(0xd3, v.to_be_bytes());
        }
    }

    #[inline]
    pub fn write_f32(&mut self, v: f32) {
        self.put5(0xca, v.to_be_bytes());
    }

    #[inline]
    pub fn write_f64(&mut self, v: f64) {
        self.put9(0xcb, v.to_be_bytes());
    }

    #[inline]
    pub fn write_array_len(&mut self, n: u32) {
        if n <= 15 {
            self.put1(0x90 | n as u8);
        } else if n <= u32::from(u16::MAX) {
            self.put3(0xdc, (n as u16).to_be_bytes());
        } else {
            self.put5(0xdd, n.to_be_bytes());
        }
    }

    #[inline]
    pub fn write_map_len(&mut self, n: u32) {
        if n <= 15 {
            self.put1(0x80 | n as u8);
        } else if n <= u32::from(u16::MAX) {
            self.put3(0xde, (n as u16).to_be_bytes());
        } else {
            self.put5(0xdf, n.to_be_bytes());
        }
    }

    #[inline]
    pub fn write_str(&mut self, s: &str) {
        let n = s.len();
        if n <= 31 {
            self.put1(0xa0 | n as u8);
        } else if n <= usize::from(u8::MAX) {
            self.put2(0xd9, n as u8);
        } else if n <= usize::from(u16::MAX) {
            self.put3(0xda, (n as u16).to_be_bytes());
        } else {
            self.put5(0xdb, (n as u32).to_be_bytes());
        }
        self.buf.extend_from_slice(s.as_bytes());
    }

    #[inline]
    pub fn write_bin(&mut self, b: &[u8]) {
        let n = b.len();
        if n <= usize::from(u8::MAX) {
            self.put2(0xc4, n as u8);
        } else if n <= usize::from(u16::MAX) {
            self.put3(0xc5, (n as u16).to_be_bytes());
        } else {
            self.put5(0xc6, (n as u32).to_be_bytes());
        }
        self.buf.extend_from_slice(b);
    }

    /// Вставляет уже закодированное Codec-значение как есть (без bin-обёртки).
    #[inline]
    pub fn write_raw_value(&mut self, encoded: &[u8]) {
        self.buf.extend_from_slice(encoded);
    }

    // ---- flat fixed-width LE writes (без тегов, без varint) ----

    #[inline]
    pub fn write_u8_flat(&mut self, v: u8) {
        self.put1(v);
    }

    #[inline]
    pub fn write_i8_flat(&mut self, v: i8) {
        self.put1(v as u8);
    }

    #[inline]
    pub fn write_u16_flat(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i16_flat(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u32_flat(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i32_flat(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u64_flat(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i64_flat(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_bool_flat(&mut self, v: bool) {
        self.put1(if v { 1 } else { 0 });
    }

    #[inline]
    pub fn write_f32_flat(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_f64_flat(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
}
