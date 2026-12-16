use bytes::Bytes;

use crate::error::{WireError, WireErrorKind, WireResult};
use crate::traits::{FixedFlat, FlatDecode, FlatEncode, FlatModel, Measured, WireDecode, WireEncode};
use crate::{Reader, Writer};

macro_rules! uint_impl {
    ($($t:ty),*) => {$(
        impl WireEncode for $t {
            #[inline]
            fn encode_wire(&self, w: &mut Writer) -> WireResult<()> { w.write_u64(u64::from(*self)); Ok(()) }
        }
        impl WireDecode for $t {
            #[inline]
            fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> { r.read_uint() }
        }
    )*}
}
macro_rules! int_impl {
    ($($t:ty),*) => {$(
        impl WireEncode for $t {
            #[inline]
            fn encode_wire(&self, w: &mut Writer) -> WireResult<()> { w.write_i64(i64::from(*self)); Ok(()) }
        }
        impl WireDecode for $t {
            #[inline]
            fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> { r.read_int() }
        }
    )*}
}
uint_impl!(u8, u16, u32, u64);
int_impl!(i8, i16, i32, i64);

impl WireEncode for u128 {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        let hi = (*self >> 64) as u64;
        let lo = *self as u64;
        w.write_array_len(2);
        w.write_u64(hi);
        w.write_u64(lo);
        Ok(())
    }
}
impl WireDecode for u128 {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let n = r.read_array_len()? as usize;
        if n != 2 {
            return Err(WireError::new(WireErrorKind::LengthMismatch { expected: 2, found: n }, r.position()));
        }
        let hi: u64 = r.read_uint()?;
        let lo: u64 = r.read_uint()?;
        Ok(((hi as u128) << 64) | (lo as u128))
    }
}

impl WireEncode for i128 {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        let val = *self as u128;
        let hi = (val >> 64) as u64;
        let lo = val as u64;
        w.write_array_len(2);
        w.write_u64(hi);
        w.write_u64(lo);
        Ok(())
    }
}
impl WireDecode for i128 {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let n = r.read_array_len()? as usize;
        if n != 2 {
            return Err(WireError::new(WireErrorKind::LengthMismatch { expected: 2, found: n }, r.position()));
        }
        let hi: u64 = r.read_uint()?;
        let lo: u64 = r.read_uint()?;
        let val: u128 = ((hi as u128) << 64) | (lo as u128);
        Ok(val as i128)
    }
}

impl WireEncode for bool {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_bool(*self);
        Ok(())
    }
}
impl WireDecode for bool {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        r.read_bool()
    }
}

// ---- flat fixed-width: FlatModel + FixedFlat для примитивов ----

macro_rules! fixed_flat_impl {
    ($($t:ty => $n:expr),*) => {$(
        impl FlatModel for $t {
            const LEN: usize = $n;
        }
        impl FixedFlat<$n> for $t {
            #[inline(always)]
            fn encode_fixed(&self, dst: &mut [u8; $n]) {
                *dst = self.to_le_bytes();
            }
            #[inline(always)]
            fn decode_fixed(src: &[u8; $n]) -> WireResult<Self> {
                Ok(Self::from_le_bytes(*src))
            }
        }
    )*}
}

fixed_flat_impl! {
    u8 => 1, i8 => 1,
    u16 => 2, i16 => 2,
    u32 => 4, i32 => 4, f32 => 4,
    u64 => 8, i64 => 8, f64 => 8
}

impl FlatModel for bool {
    const LEN: usize = 1;
}
impl FixedFlat<1> for bool {
    #[inline(always)]
    fn encode_fixed(&self, dst: &mut [u8; 1]) {
        dst[0] = if *self { 1 } else { 0 };
    }
    #[inline(always)]
    fn decode_fixed(src: &[u8; 1]) -> WireResult<Self> {
        match src[0] {
            0 => Ok(false),
            1 => Ok(true),
            b => Err(WireError::new(WireErrorKind::TypeMismatch { expected: "flat bool (0/1)", found: b }, 0)),
        }
    }
}

// ---- flat variable-width: Bytes/String/&str/RestBytes ----

/// `Bytes` ↔ flat: `u32` LE длина + сырые байты (с проверкой лимита, не поглощает остаток буфера).
impl FlatEncode for Bytes {
    #[inline]
    fn flat_encode(&self, w: &mut Writer) -> WireResult<()> {
        let n = u32::try_from(self.len()).map_err(|_| WireError::new(WireErrorKind::LimitExceeded("flat bytes length"), w.len()))?;
        w.write_u32_flat(n);
        w.write_raw_value(self);
        Ok(())
    }
}
impl FlatDecode for Bytes {
    #[inline]
    fn flat_decode(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let n = r.read_u32_flat()? as usize;
        if n > r.remaining() {
            return Err(WireError::new(WireErrorKind::UnexpectedEof, at));
        }
        r.take_bytes(n)
    }
}

/// `String` ↔ flat: `u32` LE длина + UTF-8 байты.
impl FlatEncode for String {
    #[inline]
    fn flat_encode(&self, w: &mut Writer) -> WireResult<()> {
        let b = self.as_bytes();
        let n = u32::try_from(b.len()).map_err(|_| WireError::new(WireErrorKind::LimitExceeded("flat string length"), w.len()))?;
        w.write_u32_flat(n);
        w.write_raw_value(b);
        Ok(())
    }
}
impl FlatDecode for String {
    #[inline]
    fn flat_decode(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let n = r.read_u32_flat()? as usize;
        if n > r.remaining() {
            return Err(WireError::new(WireErrorKind::UnexpectedEof, at));
        }
        let b = r.take_bytes(n)?;
        std::str::from_utf8(&b).map(|s| s.to_owned()).map_err(|_| WireError::new(WireErrorKind::InvalidUtf8, at))
    }
}

impl FlatEncode for str {
    #[inline]
    fn flat_encode(&self, w: &mut Writer) -> WireResult<()> {
        let n = u32::try_from(self.len()).map_err(|_| WireError::new(WireErrorKind::LimitExceeded("flat str length"), w.len()))?;
        w.write_u32_flat(n);
        w.write_raw_value(self.as_bytes());
        Ok(())
    }
}

// ---- mp WireEncode/WireDecode для f32/f64/String/Bytes/Option/Vec/Box/HashSet ----

impl WireEncode for f32 {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_f32(*self);
        Ok(())
    }
}
impl WireDecode for f32 {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        r.read_f32()
    }
}
impl WireEncode for f64 {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_f64(*self);
        Ok(())
    }
}
impl WireDecode for f64 {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        r.read_f64()
    }
}

impl WireEncode for String {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_str(self);
        Ok(())
    }
}
impl WireDecode for String {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        r.read_string()
    }
}

/// `Bytes` ↔ `bin`; при декодировании делит исходную аллокацию.
impl WireEncode for Bytes {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        w.write_bin(self);
        Ok(())
    }
}
impl WireDecode for Bytes {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        r.read_bin()
    }
}

impl<T: WireEncode> WireEncode for Option<T> {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        match self {
            None => { w.write_nil(); Ok(()) }
            Some(v) => v.encode_wire(w),
        }
    }
}
impl<T: WireDecode> WireDecode for Option<T> {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        if r.read_nil_opt()? { Ok(None) } else { T::decode_wire(r).map(Some) }
    }
}

impl<T: WireEncode> WireEncode for Vec<T> {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        let n = u32::try_from(self.len())
            .map_err(|_| WireError::new(WireErrorKind::LimitExceeded("array length"), w.len()))?;
        w.write_array_len(n);
        for item in self {
            item.encode_wire(w)?;
        }
        Ok(())
    }
}
impl<T: WireDecode> WireDecode for Vec<T> {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let n = r.read_array_len()? as usize;
        if n > r.remaining() {
            return Err(WireError::new(WireErrorKind::UnexpectedEof, at));
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(T::decode_wire(r)?);
        }
        Ok(out)
    }
}

impl<T: WireEncode + ?Sized> WireEncode for Box<T> {
    #[inline]
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        (**self).encode_wire(w)
    }
}
impl<T: WireDecode> WireDecode for Box<T> {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        T::decode_wire(r).map(Box::new)
    }
}

impl Measured for Bytes {
    fn measured_len(&self) -> usize { self.len() }
}
impl Measured for String {
    fn measured_len(&self) -> usize { self.len() }
}
impl<T> Measured for Vec<T> {
    fn measured_len(&self) -> usize { self.len() }
}

/// Порядок элементов `HashSet` недетерминирован: побайтовое равенство возможно
/// только при одинаковом порядке итерации (см. §10a: блокирующее решение для
/// кодирования множеств в подписанных или сравниваемых данных).
impl<T: WireEncode, S> WireEncode for std::collections::HashSet<T, S> {
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()> {
        let n = u32::try_from(self.len())
            .map_err(|_| WireError::new(WireErrorKind::LimitExceeded("array length"), w.len()))?;
        w.write_array_len(n);
        for item in self {
            item.encode_wire(w)?;
        }
        Ok(())
    }
}

impl<T, S> WireDecode for std::collections::HashSet<T, S>
where
    T: WireDecode + Eq + std::hash::Hash,
    S: std::hash::BuildHasher + Default,
{
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        let at = r.position();
        let n = r.read_array_len()? as usize;
        if n > r.remaining() {
            return Err(WireError::new(WireErrorKind::UnexpectedEof, at));
        }
        let mut out = Self::with_capacity_and_hasher(n, S::default());
        for _ in 0..n {
            out.insert(T::decode_wire(r)?);
        }
        Ok(out)
    }
}
