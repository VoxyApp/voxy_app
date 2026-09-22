//! Repositories.
//!
//! Each repository owns the SQL for one aggregate. Nothing else in the
//! codebase should write raw SQL — services call repositories.

pub mod client_repo;
pub mod role_repo;
pub mod session_repo;
pub mod tenant_repo;
pub mod user_repo;

pub use client_repo::ClientRepo;
pub use role_repo::RoleRepo;
pub use session_repo::SessionRepo;
pub use tenant_repo::TenantRepo;
pub use user_repo::UserRepo;
