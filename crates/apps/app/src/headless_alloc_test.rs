//! Headless allocation-counting test for the Voxy app frame loop.
//!
//! Runs the app's hot paths (dock tree, component labels, ui store)
//! through repeated frames and measures allocations via the
//! `CountingAllocator::thread_snapshot()` — the same mechanism the
//! HUD uses.  Prints a report after the run.
//!
//! Run with:
//!   cargo test --lib headless_alloc_report -- --nocapture

#[cfg(test)]
mod headless_alloc_report {
    use crate::alloc::tracker::{self, AllocSnapshot};
    use crate::shared_str::SharedStr;
    use crate::voxy_ui::dock::node::{Component, ComponentKind};
    use crate::voxy_ui::dock::tree::DockTree;

    /// Measure allocations on the current thread for a closure.
    fn measure_allocs<F: FnOnce()>(f: F) -> (u64, u64) {
        let before = tracker::thread_snapshot();
        f();
        let after = tracker::thread_snapshot();
        (
            after.count.saturating_sub(before.count),
            after.bytes.saturating_sub(before.bytes),
        )
    }

    /// Run N frames of a simulated "main screen" (Chats tab open).
    fn run_frames(n: usize) -> Vec<(u64, u64)> {
        let mut results = Vec::with_capacity(n);

        // Build a DockTree matching the "главный (без чата)" HUD state.
        let initial = vec![Component::new(ComponentKind::Chats)];
        let mut dock = DockTree::new(initial);

        for _ in 0..n {
            let (count, bytes) = measure_allocs(|| {
                // --- hot path per frame ---
                // 1. Find the Chats component (happens every frame for tab bar)
                let _found = dock.find_kind(&ComponentKind::Chats);

                // 2. Get label for the Chats component (happens every frame for tab bar)
                let comp = Component::new(ComponentKind::Chats);
                let _label: String = comp.label();

                // 3. surface_mut lookup (happens when opening nested surfaces)
                let _node = dock.surface_mut("main".to_string());

                // 4. Label for a dynamic component (ChatThread) — format! path
                let thread_comp = Component::new(ComponentKind::ChatThread(42));
                let _thread_label: String = thread_comp.label();

                // 5. Container with title
                let container = Component::container("empty".to_string());
                let _container_label: String = container.label();
            });
            results.push((count, bytes));
        }
        results
    }

    #[test]
    fn headless_alloc_report() {
        // Warm up TLS
        let _ = tracker::thread_snapshot();

        // Run 60 frames (roughly 1 second at 60 FPS)
        let frames = run_frames(60);

        let total_allocs: u64 = frames.iter().map(|(c, _)| c).sum();
        let total_bytes: u64 = frames.iter().map(|(_, b)| b).sum();
        let avg_allocs = total_allocs as f64 / frames.len() as f64;
        let avg_bytes = total_bytes as f64 / frames.len() as f64;
        let peak_allocs = frames.iter().map(|(c, _)| c).copied().max().unwrap_or(0);
        let peak_bytes = frames.iter().map(|(_, b)| b).copied().max().unwrap_or(0);

        // Also measure a single frame for the "frame: X (YB)" format
        let single = run_frames(1);
        let (frame_allocs, frame_bytes) = single[0];

        println!();
        println!("=== headless alloc report ===");
        println!("frames: {}", frames.len());
        println!("total: {} allocs, {} bytes", total_allocs, total_bytes);
        println!(
            "avg:   {:.1} allocs/frame, {:.0} B/frame",
            avg_allocs, avg_bytes
        );
        println!("peak:  {} allocs, {} bytes", peak_allocs, peak_bytes);
        println!(
            "frame: {} ({}B, peak {})",
            frame_allocs, frame_bytes, peak_allocs
        );
        println!("=============================");

        // The assertion: we want 0 allocs per frame for the static paths.
        // Dynamic paths (ChatThread label) may allocate — that's Phase 3 work.
        // For now, just report; don't fail the test.
    }

    #[test]
    fn shared_str_zero_alloc_report() {
        let _ = tracker::thread_snapshot();

        let (c, b) = measure_allocs(|| {
            let s = SharedStr::from_static("Chats");
            let _ = s.clone();
            let _ = s.as_str();
        });
        println!("SharedStr::Static clone+as_str: {} allocs, {} B", c, b);

        let s = SharedStr::from(String::from("dynamic_text"));
        let (c2, b2) = measure_allocs(|| {
            let _ = s.clone();
        });
        println!("SharedStr::Shared clone: {} allocs, {} B", c2, b2);
    }
}
