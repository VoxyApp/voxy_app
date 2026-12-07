use bytes::Bytes;

use crate::error::{WireError, WireErrorKind, WireResult};
use crate::traits::{Measured, WireDecode, WireEncode};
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
    )*};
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
    )*};
}
uint_impl!(u8, u16, u32, u64);
int_impl!(i8, i16, i32, i64);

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
            None => {
                w.write_nil();
                Ok(())
            }
            Some(v) => v.encode_wire(w),
        }
    }
}
impl<T: WireDecode> WireDecode for Option<T> {
    #[inline]
    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self> {
        if r.read_nil_opt()? {
            Ok(None)
        } else {
            T::decode_wire(r).map(Some)
        }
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
        // Каждый элемент ≥1 байт: счётчик проверяется до выделения памяти.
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
    fn measured_len(&self) -> usize {
        self.len()
    }
}
impl Measured for String {
    fn measured_len(&self) -> usize {
        self.len()
    }
}
impl<T> Measured for Vec<T> {
    fn measured_len(&self) -> usize {
        self.len()
    }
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
