use bytes::Bytes;

use crate::error::{WireError, WireErrorKind, WireResult};

/// Максимальная вложенность моделей при декодировании.
const MAX_DEPTH: u16 = 64;

// ---- чистые функции над (&[u8], pos): адрес `Reader` никуда не утекает, поэтому
// ---- позиция живёт в регистре, а не в памяти (важно для горячего пути).

#[cold]
#[inline(never)]
fn eof_at(pos: usize) -> WireError {
    WireError::new(WireErrorKind::UnexpectedEof, pos)
}

#[cold]
#[inline(never)]
fn mismatch_at(expected: &'static str, found: u8, at: usize) -> WireError {
    WireError::new(WireErrorKind::TypeMismatch { expected, found }, at)
}

#[cold]
#[inline(never)]
fn out_of_range_at(at: usize) -> WireError {
    WireError::new(WireErrorKind::IntOutOfRange, at)
}

#[inline]
fn byte_at(buf: &[u8], pos: usize) -> WireResult<u8> {
    buf.get(pos).copied().ok_or_else(|| eof_at(pos))
}

#[inline]
fn be_at<const N: usize>(buf: &[u8], pos: usize) -> WireResult<[u8; N]> {
    match pos.checked_add(N).and_then(|e| buf.get(pos..e)) {
        Some(s) => {
            let mut out = [0u8; N];
            out.copy_from_slice(s);
            Ok(out)
        }
        None => Err(eof_at(pos)),
    }
}

/// Любое валидное целое представление неотрицательного значения → (значение, новая позиция).
#[inline]
fn uint_at(buf: &[u8], pos: usize) -> WireResult<(u64, usize)> {
    let tag = byte_at(buf, pos)?;
    let p = pos + 1;
    match tag {
        0x00..=0x7f => Ok((u64::from(tag), p)),
        0xcc => Ok((u64::from(byte_at(buf, p)?), p + 1)),
        0xcd => Ok((u64::from(u16::from_be_bytes(be_at(buf, p)?)), p + 2)),
        0xce => Ok((u64::from(u32::from_be_bytes(be_at(buf, p)?)), p + 4)),
        0xcf => Ok((u64::from_be_bytes(be_at(buf, p)?), p + 8)),
        0xd0 => u64::try_from(byte_at(buf, p)? as i8).map(|v| (v, p + 1)).map_err(|_| out_of_range_at(pos)),
        0xd1 => u64::try_from(i16::from_be_bytes(be_at(buf, p)?)).map(|v| (v, p + 2)).map_err(|_| out_of_range_at(pos)),
        0xd2 => u64::try_from(i32::from_be_bytes(be_at(buf, p)?)).map(|v| (v, p + 4)).map_err(|_| out_of_range_at(pos)),
        0xd3 => u64::try_from(i64::from_be_bytes(be_at(buf, p)?)).map(|v| (v, p + 8)).map_err(|_| out_of_range_at(pos)),
        0xe0..=0xff => Err(out_of_range_at(pos)),
        b => Err(mismatch_at("integer", b, pos)),
    }
}

/// Любое валидное целое; `uint64 > i64::MAX` — ошибка (не оборачивается).
#[inline]
fn int_at(buf: &[u8], pos: usize) -> WireResult<(i64, usize)> {
    let tag = byte_at(buf, pos)?;
    let p = pos + 1;
    match tag {
        0x00..=0x7f => Ok((i64::from(tag), p)),
        0xe0..=0xff => Ok((i64::from(tag as i8), p)),
        0xcc => Ok((i64::from(byte_at(buf, p)?), p + 1)),
        0xcd => Ok((i64::from(u16::from_be_bytes(be_at(buf, p)?)), p + 2)),
        0xce => Ok((i64::from(u32::from_be_bytes(be_at(buf, p)?)), p + 4)),
        0xcf => i64::try_from(u64::from_be_bytes(be_at(buf, p)?)).map(|v| (v, p + 8)).map_err(|_| out_of_range_at(pos)),
        0xd0 => Ok((i64::from(byte_at(buf, p)? as i8), p + 1)),
        0xd1 => Ok((i64::from(i16::from_be_bytes(be_at(buf, p)?)), p + 2)),
        0xd2 => Ok((i64::from(i32::from_be_bytes(be_at(buf, p)?)), p + 4)),
        0xd3 => Ok((i64::from_be_bytes(be_at(buf, p)?), p + 8)),
        b => Err(mismatch_at("integer", b, pos)),
    }
}

#[inline]
fn bin_len_at(buf: &[u8], pos: usize) -> WireResult<(usize, usize)> {
    let tag = byte_at(buf, pos)?;
    let p = pos + 1;
    match tag {
        0xc4 => Ok((usize::from(byte_at(buf, p)?), p + 1)),
        0xc5 => Ok((usize::from(u16::from_be_bytes(be_at(buf, p)?)), p + 2)),
        0xc6 => Ok((u32::from_be_bytes(be_at(buf, p)?) as usize, p + 4)),
        b => Err(mismatch_at("bin", b, pos)),
    }
}

#[inline]
fn str_len_at(buf: &[u8], pos: usize) -> WireResult<(usize, usize)> {
    let tag = byte_at(buf, pos)?;
    let p = pos + 1;
    match tag {
        0xa0..=0xbf => Ok((usize::from(tag & 0x1f), p)),
        0xd9 => Ok((usize::from(byte_at(buf, p)?), p + 1)),
        0xda => Ok((usize::from(u16::from_be_bytes(be_at(buf, p)?)), p + 2)),
        0xdb => Ok((u32::from_be_bytes(be_at(buf, p)?) as usize, p + 4)),
        b => Err(mismatch_at("str", b, pos)),
    }
}

/// Ограниченный итеративный пропуск одного значения: без рекурсии, счётчик
/// ожидаемых значений не превышает остаток буфера. Тот же механизм служит
/// прямой совместимости и sparse-проекциям. Возвращает позицию за значением.
fn skip_at(buf: &[u8], mut pos: usize) -> WireResult<usize> {
    let mut pending: u64 = 1;
    while pending > 0 {
        pending -= 1;
        let at = pos;
        let tag = byte_at(buf, pos)?;
        pos += 1;
        let skip: usize = match tag {
            0x00..=0x7f | 0xe0..=0xff | 0xc0 | 0xc2 | 0xc3 => 0,
            0x80..=0x8f => {
                pending += 2 * u64::from(tag & 0x0f);
                0
            }
            0x90..=0x9f => {
                pending += u64::from(tag & 0x0f);
                0
            }
            0xa0..=0xbf => usize::from(tag & 0x1f),
            0xc1 => return Err(mismatch_at("value", tag, at)),
            0xc4 | 0xd9 => {
                let n = usize::from(byte_at(buf, pos)?);
                pos += 1;
                n
            }
            0xc5 | 0xda => {
                let n = usize::from(u16::from_be_bytes(be_at(buf, pos)?));
                pos += 2;
                n
            }
            0xc6 | 0xdb => {
                let n = u32::from_be_bytes(be_at(buf, pos)?) as usize;
                pos += 4;
                n
            }
            0xc7 => {
                let n = usize::from(byte_at(buf, pos)?) + 1;
                pos += 1;
                n
            }
            0xc8 => {
                let n = usize::from(u16::from_be_bytes(be_at(buf, pos)?)) + 1;
                pos += 2;
                n
            }
            0xc9 => {
                let n = (u32::from_be_bytes(be_at(buf, pos)?) as usize).saturating_add(1);
                pos += 4;
                n
            }
            0xca | 0xce | 0xd2 => 4,
            0xcb | 0xcf | 0xd3 => 8,
            0xcc | 0xd0 => 1,
            0xcd | 0xd1 => 2,
            0xd4 => 2,
            0xd5 => 3,
            0xd6 => 5,
            0xd7 => 9,
            0xd8 => 17,
            0xdc => {
                pending += u64::from(u16::from_be_bytes(be_at(buf, pos)?));
                pos += 2;
                0
            }
            0xdd => {
                pending += u64::from(u32::from_be_bytes(be_at(buf, pos)?));
                pos += 4;
                0
            }
            0xde => {
                pending += 2 * u64::from(u16::from_be_bytes(be_at(buf, pos)?));
                pos += 2;
                0
            }
            0xdf => {
                pending += 2 * u64::from(u32::from_be_bytes(be_at(buf, pos)?));
                pos += 4;
                0
            }
        };
        pos = match pos.checked_add(skip).filter(|e| *e <= buf.len()) {
            Some(e) => e,
            None => return Err(eof_at(pos)),
        };
        // Каждое ожидаемое значение занимает ≥1 байт: ложные длины отсекаются сразу.
        if pending > (buf.len() - pos) as u64 {
            return Err(eof_at(at));
        }
    }
    Ok(pos)
}

/// Проверяющий читатель Codec поверх `Bytes`.
///
/// Заимствует владельца: срезы (`read_bin`, `read_raw_value`) делят исходную
/// аллокацию без копирования, а refcount трогают только они. Каждая арифметика
/// курсора проверена.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    owner: &'a Bytes,
    data: &'a [u8],
    pos: usize,
    depth: u16,
}

impl<'a> Reader<'a> {
    #[inline]
    pub fn new(buf: &'a Bytes) -> Self {
        Self { owner: buf, data: buf.as_ref(), pos: 0, depth: 0 }
    }

    #[inline]
    pub fn position(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// Неизменяемый срез оставшейся части буфера (для `FlatDecode::from_bytes` проекций
    /// и `#[codec(rest)]` payload — zero-copy, без аллокации).
    #[inline(always)]
    pub fn remaining_slice(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    /// Владелец `Bytes`, из которого взят срез — для zero-copy payload.
    #[inline]
    pub fn owner(&self) -> &Bytes {
        self.owner
    }

    /// Пропуск ровно `n` байт без разбора тегов (raw flat payload).
    #[inline]
    pub fn skip_bytes(&mut self, n: usize) -> WireResult<()> {
        let end = self.pos.checked_add(n).ok_or_else(|| WireError::new(WireErrorKind::UnexpectedEof, self.pos))?;
        if end > self.data.len() {
            return Err(WireError::new(WireErrorKind::UnexpectedEof, self.pos));
        }
        self.pos = end;
        Ok(())
    }

    /// Строгое завершение: после значения не должно остаться байт.
    pub fn finish(&self) -> WireResult<()> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(WireError::new(WireErrorKind::TrailingBytes, self.pos))
        }
    }

    #[inline]
    pub fn descend(&mut self) -> WireResult<()> {
        if self.depth >= MAX_DEPTH {
            return Err(WireError::new(WireErrorKind::LimitExceeded("depth"), self.pos));
        }
        self.depth += 1;
        Ok(())
    }

    #[inline]
    pub fn ascend(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    #[inline]
    fn byte(&mut self) -> WireResult<u8> {
        let b = byte_at(self.data, self.pos)?;
        self.pos += 1;
        Ok(b)
    }

    #[inline]
    fn take_ref(&mut self, n: usize) -> WireResult<&'a [u8]> {
        let data: &'a [u8] = self.data;
        match self.pos.checked_add(n).and_then(|e| data.get(self.pos..e).map(|s| (s, e))) {
            Some((s, e)) => {
                self.pos = e;
                Ok(s)
            }
            None => Err(eof_at(self.pos)),
        }
    }

    #[inline]
    pub(crate) fn take_bytes(&mut self, n: usize) -> WireResult<Bytes> {
        let start = self.pos;
        self.take_ref(n)?;
        Ok(self.owner.slice(start..self.pos))
    }

    #[inline]
    fn be<const N: usize>(&mut self) -> WireResult<[u8; N]> {
        let v = be_at::<N>(self.data, self.pos)?;
        self.pos += N;
        Ok(v)
    }

    /// Если следующее значение — nil, потребляет его и возвращает `true`.
    #[inline]
    pub fn read_nil_opt(&mut self) -> WireResult<bool> {
        if byte_at(self.data, self.pos)? == 0xc0 {
            self.pos += 1;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    #[inline]
    pub fn read_bool(&mut self) -> WireResult<bool> {
        let at = self.pos;
        match self.byte()? {
            0xc2 => Ok(false),
            0xc3 => Ok(true),
            b => Err(mismatch_at("bool", b, at)),
        }
    }

    #[inline]
    pub fn read_array_len(&mut self) -> WireResult<u32> {
        let at = self.pos;
        match self.byte()? {
            t @ 0x90..=0x9f => Ok(u32::from(t & 0x0f)),
            0xdc => Ok(u32::from(u16::from_be_bytes(self.be()?))),
            0xdd => Ok(u32::from_be_bytes(self.be()?)),
            b => Err(mismatch_at("array", b, at)),
        }
    }

    #[inline]
    pub fn read_map_len(&mut self) -> WireResult<u32> {
        let at = self.pos;
        match self.byte()? {
            t @ 0x80..=0x8f => Ok(u32::from(t & 0x0f)),
            0xde => Ok(u32::from(u16::from_be_bytes(self.be()?))),
            0xdf => Ok(u32::from_be_bytes(self.be()?)),
            b => Err(mismatch_at("map", b, at)),
        }
    }

    /// Тег следующего значения без потребления.
    #[inline]
    pub fn peek_tag(&self) -> WireResult<u8> {
        byte_at(self.data, self.pos)
    }

    /// Любое валидное целое представление неотрицательного значения.
    #[inline]
    pub fn read_u64(&mut self) -> WireResult<u64> {
        let (v, p) = uint_at(self.data, self.pos)?;
        self.pos = p;
        Ok(v)
    }

    /// Любое валидное целое; `uint64 > i64::MAX` — ошибка (не оборачивается).
    #[inline]
    pub fn read_i64(&mut self) -> WireResult<i64> {
        let (v, p) = int_at(self.data, self.pos)?;
        self.pos = p;
        Ok(v)
    }

    #[inline]
    pub fn read_uint<T: TryFrom<u64>>(&mut self) -> WireResult<T> {
        let at = self.pos;
        T::try_from(self.read_u64()?).map_err(|_| out_of_range_at(at))
    }

    #[inline]
    pub fn read_int<T: TryFrom<i64>>(&mut self) -> WireResult<T> {
        let at = self.pos;
        T::try_from(self.read_i64()?).map_err(|_| out_of_range_at(at))
    }

    pub fn read_f32(&mut self) -> WireResult<f32> {
        let at = self.pos;
        match self.byte()? {
            0xca => Ok(f32::from_be_bytes(self.be()?)),
            b => Err(mismatch_at("f32", b, at)),
        }
    }

    pub fn read_f64(&mut self) -> WireResult<f64> {
        let at = self.pos;
        match self.byte()? {
            0xca => Ok(f64::from(f32::from_be_bytes(self.be()?))),
            0xcb => Ok(f64::from_be_bytes(self.be()?)),
            b => Err(mismatch_at("f64", b, at)),
        }
    }

    /// `bin8/16/32` → срез исходного буфера (без копирования; refcount +1).
    #[inline]
    pub fn read_bin(&mut self) -> WireResult<Bytes> {
        let (n, p) = bin_len_at(self.data, self.pos)?;
        self.pos = p;
        self.take_bytes(n)
    }

    /// `bin` как заимствованный срез: без клонирования владельца (нет refcount).
    #[inline]
    pub fn read_bin_ref(&mut self) -> WireResult<&'a [u8]> {
        let (n, p) = bin_len_at(self.data, self.pos)?;
        self.pos = p;
        self.take_ref(n)
    }

    /// `str` как заимствованный валидированный срез.
    #[inline]
    pub fn read_str_ref(&mut self) -> WireResult<&'a str> {
        let (n, p) = str_len_at(self.data, self.pos)?;
        let body_at = self.pos;
        self.pos = p;
        let bytes = self.take_ref(n)?;
        std::str::from_utf8(bytes).map_err(|_| WireError::new(WireErrorKind::InvalidUtf8, body_at))
    }

    // ---- flat fixed-width LE reads (НЕ используют mp varint-пути) ----

    /// Ровно 1 байт, без тега.
    #[inline]
    pub fn read_u8_flat(&mut self) -> WireResult<u8> {
        let b = byte_at(self.data, self.pos)?;
        self.pos += 1;
        Ok(b)
    }

    /// Ровно 1 байт, без тега (i8 диапазон не проверяется — байт как есть).
    #[inline]
    pub fn read_i8_flat(&mut self) -> WireResult<i8> {
        let b = byte_at(self.data, self.pos)? as i8;
        self.pos += 1;
        Ok(b)
    }

    /// 2 байта LE, без тега.
    #[inline]
    pub fn read_u16_flat(&mut self) -> WireResult<u16> {
        Ok(u16::from_le_bytes(self.le::<2>()?))
    }

    /// 2 байта LE, без тега.
    #[inline]
    pub fn read_i16_flat(&mut self) -> WireResult<i16> {
        Ok(i16::from_le_bytes(self.le::<2>()?))
    }

    /// 4 байта LE, без тега.
    #[inline]
    pub fn read_u32_flat(&mut self) -> WireResult<u32> {
        Ok(u32::from_le_bytes(self.le::<4>()?))
    }

    /// 4 байта LE, без тега.
    #[inline]
    pub fn read_i32_flat(&mut self) -> WireResult<i32> {
        Ok(i32::from_le_bytes(self.le::<4>()?))
    }

    /// 8 байт LE, без тега.
    #[inline]
    pub fn read_u64_flat(&mut self) -> WireResult<u64> {
        Ok(u64::from_le_bytes(self.le::<8>()?))
    }

    /// 8 байт LE, без тега.
    #[inline]
    pub fn read_i64_flat(&mut self) -> WireResult<i64> {
        Ok(i64::from_le_bytes(self.le::<8>()?))
    }

    /// Ровно 1 байт bool (0/1), без тега.
    #[inline]
    pub fn read_bool_flat(&mut self) -> WireResult<bool> {
        let at = self.pos;
        let b = byte_at(self.data, self.pos)?;
        self.pos += 1;
        match b {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(mismatch_at("flat bool (0/1)", b, at)),
        }
    }

    /// 4 байта LE, без тега.
    #[inline]
    pub fn read_f32_flat(&mut self) -> WireResult<f32> {
        Ok(f32::from_le_bytes(self.le::<4>()?))
    }

    /// 8 байт LE, без тега.
    #[inline]
    pub fn read_f64_flat(&mut self) -> WireResult<f64> {
        Ok(f64::from_le_bytes(self.le::<8>()?))
    }

    #[inline]
    fn le<const N: usize>(&mut self) -> WireResult<[u8; N]> {
        let data: &'a [u8] = self.data;
        match self.pos.checked_add(N).and_then(|e| data.get(self.pos..e).map(|s| (s, e))) {
            Some((s, e)) => {
                let mut out = [0u8; N];
                out.copy_from_slice(s);
                self.pos = e;
                Ok(out)
            }
            None => Err(eof_at(self.pos)),
        }
    }

    /// `str` → валидированный UTF-8 срез исходного буфера.
    pub fn read_str_bytes(&mut self) -> WireResult<Bytes> {
        let (n, p) = str_len_at(self.data, self.pos)?;
        self.pos = p;
        let body_at = self.pos;
        let b = self.take_bytes(n)?;
        core::str::from_utf8(&b).map_err(|_| WireError::new(WireErrorKind::InvalidUtf8, body_at))?;
        Ok(b)
    }

    pub fn read_string(&mut self) -> WireResult<String> {
        self.read_str_ref().map(str::to_owned)
    }

    /// Следующее закодированное значение целиком (с тегом), без bin-обёртки.
    pub fn read_raw_value(&mut self) -> WireResult<Bytes> {
        let start = self.pos;
        self.skip_value()?;
        Ok(self.owner.slice(start..self.pos))
    }

    /// Пропуск одного значения (см. `skip_at`).
    #[inline]
    pub fn skip_value(&mut self) -> WireResult<()> {
        self.pos = skip_at(self.data, self.pos)?;
        Ok(())
    }
}
