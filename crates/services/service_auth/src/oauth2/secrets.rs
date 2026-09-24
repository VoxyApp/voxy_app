use lib_crypto::{hash::Sha256Hash, random::TryRandom, secret::Secret32};

macro_rules! define_secret_type {
    ($name:ident) => {
        #[repr(transparent)]
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(pub Secret32);

        impl $name {
            pub fn try_rand() -> lib_crypto::Result<Self> {
                Ok(Self(Secret32::try_rand()?))
            }

            pub fn from_bytes(bytes: [u8; 32]) -> Self {
                Self(Secret32::from_bytes(bytes))
            }

            pub fn as_bytes(&self) -> &[u8; 32] {
                self.0.as_bytes()
            }

            pub fn hash(&self) -> Sha256Hash {
                Sha256Hash::from_secret(&self.0)
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, concat!(stringify!($name), "(<redacted>)"))
            }
        }
    };
}

define_secret_type!(SessionSecret);
define_secret_type!(StateSecret);
define_secret_type!(TokenSecret);
