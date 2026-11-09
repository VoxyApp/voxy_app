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
