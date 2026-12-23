//! `Hope::memory_usage` against what the allocator hands out.
//!
//! This file holds a single test, because it counts the allocations of the
//! whole process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use hope_encoder::{Dictionary, Hope, Scheme};

struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed on to the system allocator unchanged. The
// provided `realloc` and `alloc_zeroed` go through these two methods.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HELD.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from `System.alloc` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn memory_usage_is_what_is_held() {
    let samples: Vec<String> = (0..4000)
        .map(|i| format!("com.example{}/user/{}/item{}", i % 37, i * 7919, i * 31))
        .collect();
    let check = |what: &str, make: &dyn Fn() -> Hope| {
        let before = HELD.load(Ordering::Relaxed);
        let hope = make();
        let held = HELD.load(Ordering::Relaxed) - before;
        let reported = hope.memory_usage();
        // The slack covers small tables stored inside `Hope` itself.
        assert!(
            held.abs_diff(reported) <= 2048,
            "{what}: {reported} bytes reported, {held} held"
        );
    };
    for scheme in Scheme::ALL {
        for limit in [700, 5000, 20_000] {
            let build = || {
                Hope::builder(scheme)
                    .dict_size_limit(limit)
                    .build(&samples)
                    .unwrap()
            };
            check(&format!("{scheme} {limit} built"), &build);
            let hope = build();
            let bytes = hope.to_bytes();
            check(&format!("{scheme} {limit} loaded"), &|| {
                Hope::from_bytes(&bytes).unwrap()
            });
            // An iterator that does not know its length, as with `filter`.
            check(&format!("{scheme} {limit} by hand"), &|| {
                let intervals = hope
                    .dictionary()
                    .iter()
                    .map(|iv| (iv.boundary, iv.symbol.len(), iv.code))
                    .filter(|_| true);
                Hope::from_dictionary(Dictionary::from_intervals(intervals).unwrap()).unwrap()
            });
        }
    }
}
