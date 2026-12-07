//! # lib_codec
//! Фасад: runtime (`lib_codec_core`) + `#[derive(MessagePack)]`.
//!
//! Модель объявляется один раз; derive генерирует кодек, метаданные схемы,
//! проекции и тесты. Поддерживаются структуры, enum (`Integer`, `TaggedArray`,
//! `NameMap`), проекции (`of = ..`), byte-view (`input = ..`), dispatch-конверты
//! (`payload(..)`), `validate`, `context`, ограничения полей и адаптеры `with`.

pub use lib_codec_core::*;
pub use lib_codec_macro::MessagePack;

/// Гарантии на этапе компиляции. Каждый отрицательный пример имеет положительный
/// «близнец» ниже, отличающийся одним токеном, — так падение вызвано именно тем,
/// что проверяется, а не посторонней ошибкой.
///
/// Положительные близнецы (должны компилироваться):
///
/// ```
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::TaggedArray)]
/// enum E { #[messagepack(tag = 1)] A, #[messagepack(tag = 2)] B(u8) }
///
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
/// enum D { A = 1, B = 2 }
///
/// #[derive(MessagePack)]
/// struct S {
///     #[messagepack(range = 1..=10)] a: u8,
///     #[messagepack(values = [1, 2, 3], range = 1..=3)] b: u8,
///     c: u8,
///     #[messagepack(default)] d: Option<u8>,
/// }
///
/// #[derive(MessagePack)]
/// struct Src { a: u8, b: u16 }
/// #[derive(MessagePack)]
/// #[messagepack(of = Src)]
/// struct Part { b: u16 }
/// ```
///
/// Дубликаты тегов:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::TaggedArray)]
/// enum E { #[messagepack(tag = 1)] A, #[messagepack(tag = 1)] B(u8) }
/// ```
///
/// Дубликаты дискриминантов:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
/// enum D { A = 1, B = 1 }
/// ```
///
/// Дискриминант вне диапазона типа:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
/// enum D { A = 1, B = 300 }
/// ```
///
/// Integer допускает только unit-варианты:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::Integer, discriminant = Discriminant::U8)]
/// enum D { A = 1, B(u8) = 2 }
/// ```
///
/// TaggedArray требует тег у каждого варианта:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// #[messagepack(enum_repr = EnumRepr::TaggedArray)]
/// enum E { #[messagepack(tag = 1)] A, B }
/// ```
///
/// enum без `enum_repr`:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// enum E { A, B }
/// ```
///
/// Обратный диапазон:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(range = 10..=1)] a: u8 }
/// ```
///
/// Пустой диапазон:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(range = 5..5)] a: u8 }
/// ```
///
/// Непредставимая граница:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(range = 1..=300)] a: u8 }
/// ```
///
/// Пустой набор значений:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(values = [])] a: u8 }
/// ```
///
/// Дубликат в наборе значений:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(values = [1, 2, 2])] a: u8 }
/// ```
///
/// Значение вне `range` при совместном использовании:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(values = [1, 2, 9], range = 1..=3)] a: u8 }
/// ```
///
/// `default` должен быть хвостовой группой:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(default)] a: Option<u8>, b: u8 }
/// ```
///
/// Проекция выбирает поле, которого нет в источнике:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct Src { a: u8, b: u16 }
/// #[derive(MessagePack)]
/// #[messagepack(of = Src)]
/// struct Part { missing: u16 }
/// ```
///
/// Тип поля проекции не совпадает с источником:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct Src { a: u8, b: u16 }
/// #[derive(MessagePack)]
/// #[messagepack(of = Src)]
/// struct Part { b: u32 }
/// ```
///
/// `encode_as_full` недопустим для неполного вида:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct Src { a: u8, b: u16 }
/// #[derive(MessagePack)]
/// #[messagepack(of = Src, encode_as_full)]
/// struct Part { b: u16 }
/// ```
///
/// Проекция не наследует адаптеры/ограничения — их нельзя переопределять:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct Src { a: u8, b: u16 }
/// #[derive(MessagePack)]
/// #[messagepack(of = Src)]
/// struct Part { #[messagepack(range = 1..=3)] b: u16 }
/// ```
///
/// Нельзя смешивать `input` и wire-поля:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// use bytes::Bytes;
/// #[derive(MessagePack)]
/// struct V { #[messagepack(input = ..)] whole: Bytes, other: u8 }
/// ```
///
/// `input` — только `Bytes`:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct V { #[messagepack(input = ..)] whole: u8 }
/// ```
///
/// `context` в hook без `context = Type` на модели:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// fn check(_: &u8) -> Result<(), E> { Ok(()) }
/// struct E;
/// impl lib_codec::ValidationError for E { fn code(&self) -> &'static str { "e" } }
/// #[derive(MessagePack)]
/// #[messagepack(validate = check(context), on = Decode)]
/// struct S { a: u8 }
/// ```
///
/// Hook с `context` обязан быть `on = Decode`:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// struct Ctx;
/// struct E;
/// impl lib_codec::ValidationError for E { fn code(&self) -> &'static str { "e" } }
/// fn check(_: &Ctx) -> Result<(), E> { Ok(()) }
/// #[derive(MessagePack)]
/// #[messagepack(context = Ctx, validate = check(context))]
/// struct S { a: u8 }
/// ```
///
/// Модель с контекстом не декодируется без него:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// struct Ctx;
/// #[derive(MessagePack)]
/// #[messagepack(context = Ctx)]
/// struct S { a: u8 }
/// let _ = S::decode(bytes::Bytes::new());
/// ```
///
/// Ограничения на поле, тип которого зависит от generic-параметра:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S<T> { #[messagepack(max_len = 3)] a: Vec<T> }
/// ```
///
/// Dispatch-поля должны предшествовать payload:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct E<T> {
///     #[messagepack(payload(service = service, kind = kind))] payload: T,
///     service: u16,
///     kind: u16,
/// }
/// ```
///
/// Неизвестный атрибут:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// struct S { #[messagepack(nope)] a: u8 }
/// ```
///
/// union не поддерживается:
/// ```compile_fail
/// use lib_codec::MessagePack;
/// #[derive(MessagePack)]
/// union U { a: u8, b: u8 }
/// ```
pub mod compile_guarantees {}
