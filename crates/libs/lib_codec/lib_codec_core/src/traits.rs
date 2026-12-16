use crate::error::WireResult;
use crate::{Reader, Writer};

/// Кодирование значения в MessagePack.
pub trait WireEncode {
    fn encode_wire(&self, w: &mut Writer) -> WireResult<()>;
}

/// Декодирование значения из MessagePack.
pub trait WireDecode: Sized {
    /// `false` у частичных проекций: `decode` не требует конца буфера
    /// (проверка непрочитанного суффикса — не гарантия проекции).
    const COMPLETE: bool = true;

    fn decode_wire(r: &mut Reader<'_>) -> WireResult<Self>;
}

/// Кодирование значения в strict flat wire (fixed-width LE, no tags).
pub trait FlatEncode {
    fn flat_encode(&self, w: &mut Writer) -> WireResult<()>;
}

/// Декодирование значения из strict flat wire (fixed-width LE, no tags).
pub trait FlatDecode: Sized {
    const COMPLETE: bool = true;
    fn flat_decode(r: &mut Reader<'_>) -> WireResult<Self>;
}

/// Модель с фиксированной шириной flat-представления.
pub trait FlatModel {
    const LEN: usize;
}

/// Стековое кодирование/декодирование фиксированной ширины напрямую в `[u8; N]`,
/// без `Reader`/`Writer` и без аллокаций. `N` обязан совпадать с `FlatModel::LEN`.
pub trait FixedFlat<const N: usize>: Sized {
    fn encode_fixed(&self, dst: &mut [u8; N]);
    fn decode_fixed(src: &[u8; N]) -> WireResult<Self>;
}

/// Явный адаптер поля (`#[messagepack(with = Codec)]`), в духе `serde_with`.
/// Это тип, а не строка: разрешается при компиляции.
pub trait FieldCodec<T> {
    fn encode(value: &T, w: &mut Writer) -> WireResult<()>;
    fn decode(r: &mut Reader<'_>) -> WireResult<T>;
}

/// Измеряемая длина для `max_bytes` / `max_len`.
pub trait Measured {
    fn measured_len(&self) -> usize;
}

/// Типизированная ошибка проверки модели → статический код (без аллокаций).
pub trait ValidationError {
    fn code(&self) -> &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldSchema {
    pub name: &'static str,
    pub index: u16,
    pub has_default: bool,
}

/// Метаданные схемы. `version` — единственный источник версии payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schema {
    pub name: &'static str,
    pub version: u16,
    /// Поля структуры (пусто у enum).
    pub fields: &'static [FieldSchema],
    /// Варианты enum (пусто у структур).
    pub variants: &'static [VariantSchema],
}

/// Метаданные варианта enum: тег/дискриминант (если есть в wire) и поля.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariantSchema {
    pub name: &'static str,
    pub tag: Option<i64>,
    pub fields: &'static [FieldSchema],
}

pub trait WireModel {
    const SCHEMA: Schema;
}

/// Поле flat-источника: позиция, тип и flat-декодер (для flat-проекций).
/// Генерируется `#[codec(flat)]` источника в `__mp_fields_<имя>`; проекции
/// ссылаются на него через компилятор.
pub trait FlatSourceField {
    const POS: usize;
    /// Смещение поля от начала flat-кадра (сумма ширин предыдущих полей источника).
    const OFFSET: usize;
    /// Ширина поля в flat-кадре (0 для variable-width, напр. raw payload / `#[codec(rest)]`).
    const LEN: usize;
    type Ty;
    fn flat_decode(r: &mut Reader<'_>) -> WireResult<Self::Ty>;
    fn flat_encode(value: &Self::Ty, w: &mut Writer) -> WireResult<()>;
}

/// Поле схемы-источника: позиция, тип и декодер с адаптером источника.
/// Генерируется derive'ом источника (модуль `__mp_fields_<имя>`); проекции
/// ссылаются на него через компилятор, а не через сканирование исходников.
pub trait SourceField {
    const POS: usize;
    type Ty;
    fn decode(r: &mut Reader<'_>) -> WireResult<Self::Ty>;
    fn encode(value: &Self::Ty, w: &mut Writer) -> WireResult<()>;
}

#[doc(hidden)]
pub const fn const_max(a: usize, b: usize) -> usize {
    if a > b { a } else { b }
}

/// Тело payload'а, вариант которого определяется внешним ключом (`service`/`kind`
/// из уже прочитанного заголовка), а не тегом внутри тела.
pub trait Dispatch<K>: Sized {
    /// Ключ, который обязан совпасть с заголовком при кодировании.
    fn key(&self) -> K;
    fn encode_body(&self, w: &mut Writer) -> WireResult<()>;
    fn decode_body(key: K, r: &mut Reader<'_>) -> WireResult<Self>;
}

/// Декодирование модели, которой нужен внешний контекст (`context = Ty`).
/// Контекст передаётся ссылкой извне; из недоверенного входа он не извлекается.
pub trait WireDecodeCtx<C>: Sized {
    fn decode_wire_ctx(r: &mut Reader<'_>, ctx: &C) -> WireResult<Self>;
}
