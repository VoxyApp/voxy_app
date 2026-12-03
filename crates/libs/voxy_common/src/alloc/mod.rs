pub mod tracker;

#[macro_export]
macro_rules! alloc_scope {
    ($name:expr) => {
        #[cfg(feature = "alloc-profiling")]
        let _alloc_scope_guard = $crate::alloc::tracker::enter_scope($name);
    };
}
