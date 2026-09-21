#[macro_export]
macro_rules! define_enum_with_values {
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
        $( #[$meta] )*
        #[repr(u8)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize_repr, Deserialize_repr)]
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

        impl TryFrom<u8> for $name {
            type Error = crate::Error;

            fn try_from(value: u8) -> Result<Self, Self::Error> {
                match value {
                    $( $value => Ok(Self::$variant), )*
                    _ => Err($crate::Error::$error_variant(value)),
                }
            }
        }
    };
}
