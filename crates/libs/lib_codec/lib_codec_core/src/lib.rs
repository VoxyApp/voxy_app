//! # lib_codec_core
//! Runtime кодека: проверяющие Reader/Writer, трейты, ошибки, метаданные схемы.
//!
//! Правило ширины целых: энкодер пишет минимальную форму, декодер принимает любую.

mod error;
mod impls;
mod reader;
pub mod test_support;
mod traits;
mod writer;

pub use bytes;
pub use error::{WireError, WireErrorKind, WireResult};
pub use reader::Reader;
pub use traits::{
    const_max, Dispatch, FieldCodec, FieldSchema, FixedFlat, FlatDecode, FlatEncode, FlatModel, FlatSourceField, Measured, Schema,
    SourceField, ValidationError, VariantSchema, WireDecode, WireDecodeCtx, WireEncode, WireModel,
};
pub use writer::Writer;

use bytes::{Bytes, BytesMut};

/// Стековое чтение фикс. блока из среза по смещению (после единой проверки длины на входе).
/// `unwrap` здесь невозможен по построению: границы уже проверены вызывающим.
#[inline(always)]
pub fn read_array<const N: usize>(buf: &[u8], offset: usize) -> &[u8; N] {
    buf[offset..offset + N].try_into().unwrap()
}

/// Стековая запись фикс. блока в срез по смещению (после единой проверки длины на входе).
#[inline(always)]
pub fn write_array<const N: usize>(buf: &mut [u8], offset: usize) -> &mut [u8; N] {
    (&mut buf[offset..offset + N]).try_into().unwrap()
}

/// Кодирует значение в новый `Bytes`.
#[inline]
pub fn encode<T: WireEncode + ?Sized>(value: &T) -> WireResult<Bytes> {
    let mut w = Writer::new();
    value.encode_wire(&mut w)?;
    Ok(w.into_bytes())
}

/// Синоним [`encode`].
#[inline]
pub fn encode_to_bytes<T: WireEncode + ?Sized>(value: &T) -> WireResult<Bytes> {
    encode(value)
}

/// Дописывает одно значение в буфер вызывающего; буфер не очищается.
/// При ошибке уже записанные байты не откатываются — такой результат отправлять нельзя.
#[inline]
pub fn encode_into<T: WireEncode + ?Sized>(value: &T, buf: &mut BytesMut) -> WireResult<()> {
    let mut w = Writer::from_buf(core::mem::take(buf));
    let res = value.encode_wire(&mut w);
    *buf = w.into_buf();
    res
}

/// Строгое декодирование: весь вход — ровно одно значение, без хвоста.
/// Для частичных проекций (`COMPLETE == false`) хвост не проверяется.
#[inline(always)]
pub fn decode<T: WireDecode>(bytes: Bytes) -> WireResult<T> {
    decode_ref(&bytes)
}

/// Как [`decode`], но без клонирования владельца: счётчик ссылок трогают только
/// поля `Bytes`.
#[inline(always)]
pub fn decode_ref<T: WireDecode>(bytes: &Bytes) -> WireResult<T> {
    let mut r = Reader::new(bytes);
    let value = T::decode_wire(&mut r)?;
    if T::COMPLETE {
        r.finish()?;
    }
    Ok(value)
}

/// Декодирует значение и возвращает смещение сразу за последним прочитанным
/// байтом (для частичных проекций — начало непрочитанного суффикса).
#[inline(always)]
pub fn decode_prefix<T: WireDecode>(bytes: &Bytes) -> WireResult<(T, usize)> {
    let mut r = Reader::new(bytes);
    let value = T::decode_wire(&mut r)?;
    Ok((value, r.position()))
}

/// Декодирование модели с внешним контекстом; полный вход — ровно одно значение.
pub fn decode_with_context<T: WireDecodeCtx<C>, C>(bytes: Bytes, ctx: &C) -> WireResult<T> {
    let mut r = Reader::new(&bytes);
    let value = T::decode_wire_ctx(&mut r, ctx)?;
    r.finish()?;
    Ok(value)
}

/// Версия payload'а: единственный источник — метаданные схемы. SQLite
/// `payload_version` и версия в IndexedDB записываются отсюда, а не из
/// независимой константы.
pub const fn payload_version<M: WireModel>() -> u16 {
    M::SCHEMA.version
}
