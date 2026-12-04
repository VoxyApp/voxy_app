pub mod control;

pub use control::{ControlHandler, ControlReader, ControlStreamExt, ControlWriter};

use lib_transport::stream::Kind;

/// Universal wire kind of the control stream. All services use `Kind::new(0)`.
pub const CONTROL_KIND: Kind = Kind::new(0);

#[cfg(feature = "model-streams")]
pub mod models;
