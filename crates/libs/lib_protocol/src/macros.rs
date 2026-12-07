#[macro_export]
macro_rules! define_enum_with_values {
    // ============================================================
    // С `repr: <type>;`
    // ============================================================
    (
        $( #[$meta:meta] )*
        $vis:vis enum $name:ident {
            unknown_error: $error_variant:ident
            repr: $repr_ty:ty ;
            $(
                $( #[$variant_meta:meta] )*
                $variant:ident = $value:expr => $str:literal
            ),* $(,)?
        }
    ) => {
        $( #[$meta] )*
        #[repr($repr_ty)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde_repr::Serialize_repr, serde_repr::Deserialize_repr)]
        $vis enum $name {
            $(
                $( #[$variant_meta] )*
                $variant = $value,
            )*
        }

        impl $name {
            /// Convert to string slice
            $vis const fn as_str(&self) -> &'static str {
                match self {
                    $( Self::$variant => $str, )*
                }
            }
        }

        // lib_codec: целое минимальной формы (как serde_repr)
        impl $crate::lib_codec::WireEncode for $name {
            #[inline]
            fn encode_wire(&self, w: &mut $crate::lib_codec::Writer) -> $crate::lib_codec::WireResult<()> {
                w.write_u64(*self as $repr_ty as u64);
                Ok(())
            }
        }

        impl $crate::lib_codec::WireDecode for $name {
            #[inline]
            fn decode_wire(r: &mut $crate::lib_codec::Reader<'_>) -> $crate::lib_codec::WireResult<Self> {
                let at = r.position();
                let v: $repr_ty = r.read_uint()?;
                <$name as TryFrom<$repr_ty>>::try_from(v).map_err(|_| {
                    $crate::lib_codec::WireError::new($crate::lib_codec::WireErrorKind::UnknownDiscriminant(v as u64), at)
                })
            }
        }

        impl TryFrom<$repr_ty> for $name {
            type Error = $crate::Error;

            fn try_from(value: $repr_ty) -> Result<Self, $crate::Error> {
                match value {
                    $( $value => Ok(Self::$variant), )*
                    _ => Err($crate::Error::$error_variant(value)),
                }
            }
        }
    };

    // ============================================================
    // Без `repr` — по умолчанию u8
    // ============================================================
    (
        $( #[$meta:meta] )*
        $vis:vis enum $name:ident {
            unknown_error: $error_variant:ident
            $(
                $( #[$variant_meta:meta] )*
                $variant:ident = $value:expr => $str:literal
            ),* $(,)?
        }
    ) => {
        $crate::define_enum_with_values! {
            $( #[$meta] )*
            $vis enum $name {
                unknown_error: $error_variant
                repr: u8 ;
                $( $( #[$variant_meta] )* $variant = $value => $str ),*
            }
        }
    };
}
