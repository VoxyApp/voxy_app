//! Data types and state stores for the Voxy UI.
//!
//! This module is being decomposed from the monolithic `data_manager.rs`.
//! The legacy `DataManager` struct still lives in `data_manager.rs` and
//! re-exports from here during migration.

pub mod mock;
pub use mock::{FAKE_HISTORY_MESSAGES, MOCK_FIRST_PAGE, MOCK_HISTORY_TOTAL, MOCK_ID_BASE, MOCK_LATENCY_SECS, MOCK_OLDER_PAGE, MockHistory, SimpleRng, mock_message, mock_message_id, next_message_id};
