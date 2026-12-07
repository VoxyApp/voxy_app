//! Макросы для генерации пар «payload-энум + kind-энум».

/// Объявляет пару «команда-энум + kind-энум» из одного списка вариантов.
///
/// Генерирует:
/// - payload-энум `$name` со **struct-вариантами** (tuple не поддерживается);
/// - kind-энум `$kind_name` (через `lib_protocol::define_enum_with_values!`);
/// - `impl Serialize` — сериализует **только тело** как tuple полей;
/// - `impl EnvelopePayload` с `deserialize_body` — match по kind;
/// - `kind()`, `service()`, `as_kind()`, `into_kind()`.
///
/// # Wire
///
/// `ChatCommand::Send { target, content, reply_to, nonce }` кодируется как
/// `[target, content, reply_to, nonce]` — без тега варианта. Вариант
/// кодируется в `Envelope.kind` (u16) в заголовке:
/// `EnvelopeKind::from_command(value as u8)`.
///
/// # Ограничения
///
/// - Только struct-варианты. Tuple-варианты не поддерживаются — если хочется
///   `MessageCreated(ChatMessage)`, пиши `MessageCreated { message: ChatMessage }`.
/// - Имена вариантов в payload и kind обязаны совпадать.
/// - `repr` обязателен. Значения команды и события должны быть `< 256`
///   (wire-поле kind — u16 с базой: команды `0x00VV`, события `0x01VV`).
#[macro_export]
macro_rules! define_service_command {
    (
        service: $service:path,
        $(#[$enum_meta:meta])*
        $vis:vis enum $name:ident => $kind_vis:vis enum $kind_name:ident {
            unknown_error: $error_variant:ident
            repr: $repr_ty:ty;

            $(
                $(#[$var_meta:meta])*
                $variant:ident = $value:expr => $str:literal : {
                    $( $(#[$fmeta:meta])* $field:ident : $ty:ty ),* $(,)?
                }
            ),* $(,)?
        }
    ) => {
        // 1. Payload enum — struct variants
        // Кодек `lib_codec`: тело без тега, вариант выбирает ключ (service, kind) из заголовка.
        // Атрибуты полей (`#[messagepack(max_bytes = ..)]` и т.д.) применяются как у обычных моделей.
        #[derive(lib_protocol::lib_codec::MessagePack)]
        #[messagepack(
            crate_path = "lib_protocol::lib_codec",
            enum_repr = EnumRepr::Dispatched,
            dispatch_key = (lib_protocol::envelope::ServiceKind, lib_protocol::envelope::EnvelopeKind),
        )]
        $(#[$enum_meta])*
        $vis enum $name {
            $(
                $(#[$var_meta])*
                #[messagepack(key = (
                    <$service as lib_protocol::envelope::ServiceTypeTrait>::SERVICE,
                    $kind_name::$variant.into_kind(),
                ))]
                $variant { $( $(#[$fmeta])* $field: $ty ),* }
            ),*
        }

        // 2. Kind enum
        lib_protocol::define_enum_with_values! {
            $kind_vis enum $kind_name {
                unknown_error: $error_variant
                repr: $repr_ty;

                $( $variant = $value => $str ),*
            }
        }

        // 2a. Compile-time guard: значения должны влезать в u8 (wire-поле).
        const _: () = {
            $(
                assert!(
                    ($value as u64) < 256,
                    "kind value must fit in u8 (wire field is a single byte for commands)"
                );
            )*
        };

        // 3. into_kind()
        impl $kind_name {
            #[inline]
            pub const fn into_kind(self) -> lib_protocol::envelope::EnvelopeKind {
                lib_protocol::envelope::EnvelopeKind::from_command(self as u8)
            }
        }

        // 4. kind / service / as_kind
        impl $name {
            pub const fn kind(&self) -> $kind_name {
                match self {
                    $( Self::$variant { .. } => $kind_name::$variant, )*
                }
            }

            #[inline]
            pub const fn service(&self) -> lib_protocol::envelope::ServiceKind {
                <$service as lib_protocol::envelope::ServiceTypeTrait>::SERVICE
            }

            #[inline]
            pub const fn as_kind(&self) -> lib_protocol::envelope::EnvelopeKind {
                self.kind().into_kind()
            }
        }

        // 5. Serialize — body as tuple of fields
        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                use ::serde::ser::SerializeTuple;
                match self {
                    $(
                        Self::$variant { $( $field ),* } => {
                            let n: usize = 0 $( + { let _ = stringify!($field); 1usize } )*;
                            let mut t = s.serialize_tuple(n)?;
                            $( t.serialize_element($field)?; )*
                            t.end()
                        }
                    )*
                }
            }
        }

        // 6. EnvelopePayload
        impl lib_protocol::envelope::EnvelopePayload for $name {
            type Service = $service;

            #[inline]
            fn envelope_kind(&self) -> lib_protocol::envelope::EnvelopeKind {
                self.kind().into_kind()
            }

            fn deserialize_body<'de, D: ::serde::Deserializer<'de>>(
                kind: lib_protocol::envelope::EnvelopeKind,
                d: D,
            ) -> Result<Self, D::Error> {
                let code = kind.command_byte().ok_or_else(|| {
                    <D::Error as ::serde::de::Error>::custom("expected command kind")
                })?;
                match code {
                    $(
                        $value => {
                            struct __BodyVisitor;
                            impl<'de> ::serde::de::Visitor<'de> for __BodyVisitor {
                                type Value = $name;
                                fn expecting(&self, f: &mut ::core::fmt::Formatter) -> ::core::fmt::Result {
                                    f.write_str(concat!(
                                        stringify!($name), "::", stringify!($variant),
                                        " body"
                                    ))
                                }
                                fn visit_seq<A: ::serde::de::SeqAccess<'de>>(
                                    self,
                                    mut seq: A,
                                ) -> Result<Self::Value, A::Error> {
                                    let mut __idx = 0usize;
                                    $(
                                        let $field: $ty = seq.next_element()?.ok_or_else(|| {
                                            <A::Error as ::serde::de::Error>::invalid_length(__idx, &self)
                                        })?;
                                        #[allow(unused_assignments)]
                                        { __idx += 1; }
                                    )*
                                    let _ = __idx;
                                    Ok($name::$variant { $( $field ),* })
                                }
                            }
                            let n: usize = 0 $( + { let _ = stringify!($field); 1usize } )*;
                            d.deserialize_tuple(n, __BodyVisitor)
                        }
                    )*
                    _ => Err(<D::Error as ::serde::de::Error>::custom(
                        format!("unknown {} kind: {code}", stringify!($name))
                    )),
                }
            }
        }
    };
}

/// То же, что [`define_service_command!`], но для событий.
///
/// Wire-kind = `EnvelopeKind::from_event(value as u8)` (`0x0100 | value`).
/// Значение события всегда `< 256`.
#[macro_export]
macro_rules! define_service_event {
    (
        service: $service:path,
        $(#[$enum_meta:meta])*
        $vis:vis enum $name:ident => $kind_vis:vis enum $kind_name:ident {
            unknown_error: $error_variant:ident
            repr: $repr_ty:ty;

            $(
                $(#[$var_meta:meta])*
                $variant:ident = $value:expr => $str:literal : {
                    $( $(#[$fmeta:meta])* $field:ident : $ty:ty ),* $(,)?
                }
            ),* $(,)?
        }
    ) => {
        // 1. Payload enum
        // Кодек `lib_codec`: тело без тега, вариант выбирает ключ (service, kind) из заголовка.
        // Атрибуты полей (`#[messagepack(max_bytes = ..)]` и т.д.) применяются как у обычных моделей.
        #[derive(lib_protocol::lib_codec::MessagePack)]
        #[messagepack(
            crate_path = "lib_protocol::lib_codec",
            enum_repr = EnumRepr::Dispatched,
            dispatch_key = (lib_protocol::envelope::ServiceKind, lib_protocol::envelope::EnvelopeKind),
        )]
        $(#[$enum_meta])*
        $vis enum $name {
            $(
                $(#[$var_meta])*
                #[messagepack(key = (
                    <$service as lib_protocol::envelope::ServiceTypeTrait>::SERVICE,
                    $kind_name::$variant.into_kind(),
                ))]
                $variant { $( $(#[$fmeta])* $field: $ty ),* }
            ),*
        }

        // 2. Kind enum
        lib_protocol::define_enum_with_values! {
            $kind_vis enum $kind_name {
                unknown_error: $error_variant
                repr: $repr_ty;

                $( $variant = $value => $str ),*
            }
        }

        // 2a. Compile-time guard: значения должны влезать в u8 (wire-поле).
        const _: () = {
            $(
                assert!(
                    ($value as u64) < 256,
                    "kind value must fit in u8 (wire field is a single byte for events)"
                );
            )*
        };

        // 3. into_kind() — со сдвигом в event-диапазон
        impl $kind_name {
            #[inline]
            pub const fn into_kind(self) -> lib_protocol::envelope::EnvelopeKind {
                lib_protocol::envelope::EnvelopeKind::from_event(self as u8)
            }
        }

        // 4. kind / service / as_kind
        impl $name {

            pub const fn kind(&self) -> $kind_name {
                match self {
                    $( Self::$variant { .. } => $kind_name::$variant, )*
                }
            }

            #[inline]
            pub const fn service(&self) -> lib_protocol::envelope::ServiceKind {
                <$service as lib_protocol::envelope::ServiceTypeTrait>::SERVICE
            }

            #[inline]
            pub const fn as_kind(&self) -> lib_protocol::envelope::EnvelopeKind {
                self.kind().into_kind()
            }
        }

        // 5. Serialize — body as tuple of fields
        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                use ::serde::ser::SerializeTuple;
                match self {
                    $(
                        Self::$variant { $( $field ),* } => {
                            let n: usize = 0 $( + { let _ = stringify!($field); 1usize } )*;
                            let mut t = s.serialize_tuple(n)?;
                            $( t.serialize_element($field)?; )*
                            t.end()
                        }
                    )*
                }
            }
        }

        // 6. EnvelopePayload
        impl lib_protocol::envelope::EnvelopePayload for $name {
            type Service = $service;

            #[inline]
            fn envelope_kind(&self) -> lib_protocol::envelope::EnvelopeKind {
                self.kind().into_kind()
            }

            fn deserialize_body<'de, D: ::serde::Deserializer<'de>>(
                kind: lib_protocol::envelope::EnvelopeKind,
                d: D,
            ) -> Result<Self, D::Error> {
                let code = kind.event_byte().ok_or_else(|| {
                    <D::Error as ::serde::de::Error>::custom("expected event kind")
                })?;
                match code {
                    $(
                        $value => {
                            struct __BodyVisitor;
                            impl<'de> ::serde::de::Visitor<'de> for __BodyVisitor {
                                type Value = $name;
                                fn expecting(&self, f: &mut ::core::fmt::Formatter) -> ::core::fmt::Result {
                                    f.write_str(concat!(
                                        stringify!($name), "::", stringify!($variant),
                                        " body"
                                    ))
                                }
                                fn visit_seq<A: ::serde::de::SeqAccess<'de>>(
                                    self,
                                    mut seq: A,
                                ) -> Result<Self::Value, A::Error> {
                                    let mut __idx = 0usize;
                                    $(
                                        let $field: $ty = seq.next_element()?.ok_or_else(|| {
                                            <A::Error as ::serde::de::Error>::invalid_length(__idx, &self)
                                        })?;
                                        #[allow(unused_assignments)]
                                        { __idx += 1; }
                                    )*
                                    let _ = __idx;
                                    Ok($name::$variant { $( $field ),* })
                                }
                            }
                            let n: usize = 0 $( + { let _ = stringify!($field); 1usize } )*;
                            d.deserialize_tuple(n, __BodyVisitor)
                        }
                    )*
                    _ => Err(<D::Error as ::serde::de::Error>::custom(
                        format!("unknown {} kind: {code}", stringify!($name))
                    )),
                }
            }
        }
    };
}
