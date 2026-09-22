pub use rand::*;

pub mod string;

pub trait Random {
    fn rand() -> Self;
}

pub trait RandomParams: Sized {
    type Params: Sized;

    fn rand(params: Self::Params) -> Self;
}
