pub mod scylla {
    pub use grapple_db::scylla::*;
}

pub use grapple_db::scylla::Client as ScyllaClient;

pub mod redis {
    pub use grapple_db::redis::*;
}

pub use grapple_db::redis::Client as RedisClient;

pub use grapple_db::Pagable;
