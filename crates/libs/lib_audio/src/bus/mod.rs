mod base;
mod clock;
mod error;
mod frame;
mod kind;
mod traits;

pub mod new;

pub mod mixer;
pub mod publishers;
pub mod subscribers;

pub use base::BaseAudioPublisher;
pub use clock::{AudioClock, AudioClockWaiter};
pub use error::{Error, Result};
pub use frame::{AudioFormat, AudioFrame};
pub use traits::{AudioComponent, AudioPublisherTrait};

pub const FRAME_SIZE: usize = 960;
