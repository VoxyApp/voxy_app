pub use rand::*;

pub mod string;

pub trait Random: Sized {
    fn rand() -> Self;
}

pub trait TryRandom: Sized {
    fn try_rand() -> crate::Result<Self>;
}

pub trait RandomParams: Sized {
    type Params: Sized;

    fn rand(params: Self::Params) -> Self;
}

pub trait TryRandomParams: Sized {
    type Params: Sized;

    fn rand(params: Self::Params) -> crate::Result<Self>;
}
