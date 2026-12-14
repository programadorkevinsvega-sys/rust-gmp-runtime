#![expect(
    unsafe_code,
    reason = "this test allocator forwards the GlobalAlloc contract to System"
)]

use std::alloc::{GlobalAlloc, Layout, System};
#[cfg(feature = "allocation-instrumentation")]
use std::backtrace::Backtrace;
#[cfg(feature = "allocation-instrumentation")]
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(feature = "allocation-instrumentation")]
use std::sync::{Mutex, OnceLock};

pub static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static ALLOCATION_BYTES: AtomicUsize = AtomicUsize::new(0);
pub static REALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);

#[cfg(feature = "allocation-instrumentation")]
static TRACE_ENABLED: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "allocation-instrumentation")]
static TRACE_LIMIT: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "allocation-instrumentation")]
static TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "allocation-instrumentation")]
static TRACE_OUTPUT: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
#[cfg(feature = "allocation-instrumentation")]
static TRACE_REQUESTED: OnceLock<bool> = OnceLock::new();
static COUNT_ALLOCATION_BYTES: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "allocation-instrumentation")]
static MEASUREMENT_ENABLED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "allocation-instrumentation")]
pub fn set_measurement_enabled(enabled: bool) {
    MEASUREMENT_ENABLED.store(enabled, Ordering::Release);
}

#[cfg(feature = "allocation-instrumentation")]
thread_local! {
    static IN_TRACE: Cell<bool> = const { Cell::new(false) };
}

#[cfg(feature = "allocation-instrumentation")]
pub fn allocation_trace_requested() -> bool {
    *TRACE_REQUESTED.get_or_init(|| std::env::var_os("RUST_GMP_TRACE_ALLOCATIONS").is_some())
}

/// Reads the byte-counting switch before the benchmark starts measuring.
///
/// Environment access may allocate, so it must never occur from the GlobalAlloc
/// callback. The callback reads only this preinitialized atomic flag.
pub fn configure_allocation_counting() {
    let enabled = std::env::var_os("RUST_GMP_COUNT_ALLOCATION_BYTES").is_some();
    COUNT_ALLOCATION_BYTES.store(enabled, Ordering::Release);
}

pub fn allocation_bytes_requested() -> bool {
    COUNT_ALLOCATION_BYTES.load(Ordering::Acquire)
}

#[cfg(feature = "allocation-instrumentation")]
pub fn maybe_start_allocation_trace(
    sample: usize,
    starts_before: usize,
    routines: usize,
    _resumes_before: usize,
    started: &mut bool,
) {
    if allocation_trace_requested() && sample == 0 && !*started && starts_before == routines {
        start_allocation_trace(8);
        *started = true;
    }
}

#[cfg(feature = "allocation-instrumentation")]
pub fn start_allocation_trace(limit: usize) {
    let output = TRACE_OUTPUT.get_or_init(|| Mutex::new(Vec::new()));
    output
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    TRACE_COUNT.store(0, Ordering::Relaxed);
    TRACE_LIMIT.store(limit, Ordering::Relaxed);
    TRACE_ENABLED.store(limit > 0, Ordering::Release);
}

#[cfg(feature = "allocation-instrumentation")]
pub fn take_allocation_traces() -> Vec<String> {
    TRACE_ENABLED.store(false, Ordering::Release);
    let output = TRACE_OUTPUT.get_or_init(|| Mutex::new(Vec::new()));
    std::mem::take(
        &mut *output
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

#[cfg(feature = "allocation-instrumentation")]
pub fn print_allocation_traces(sample: usize) {
    for (index, trace) in take_allocation_traces().iter().enumerate() {
        println!("stackful_allocation_trace sample={sample} index={index}\n{trace}");
    }
}

fn record_allocation(size: usize, _reallocation: bool) {
    #[cfg(feature = "allocation-instrumentation")]
    if !MEASUREMENT_ENABLED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "allocation-instrumentation")]
    if IN_TRACE.with(Cell::get) {
        return;
    }
    #[cfg(feature = "allocation-instrumentation")]
    rust_gmp_runtime::metrics::allocation_instrumentation::record_allocation(size, _reallocation);
    if allocation_bytes_requested() {
        ALLOCATION_BYTES.fetch_add(size, Ordering::Relaxed);
    }
    #[cfg(feature = "allocation-instrumentation")]
    {
        if TRACE_ENABLED.load(Ordering::Acquire) {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            let index = TRACE_COUNT.fetch_add(1, Ordering::Relaxed);
            let limit = TRACE_LIMIT.load(Ordering::Relaxed);
            if index < limit {
                IN_TRACE.with(|flag| flag.set(true));
                let attribution =
                    rust_gmp_runtime::metrics::allocation_instrumentation::current_context()
                        .map(|(worker, stage)| {
                            if worker == usize::MAX {
                                format!("thread=scheduler stage={}", stage.label())
                            } else {
                                format!("worker={worker} stage={}", stage.label())
                            }
                        })
                        .unwrap_or_else(|| "thread=unclassified stage=unclassified".to_owned());
                let trace = format!(
                    "allocation_bytes={size} {attribution}\\n{:?}",
                    Backtrace::force_capture()
                );
                TRACE_OUTPUT
                    .get_or_init(|| Mutex::new(Vec::new()))
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(trace);
                IN_TRACE.with(|flag| flag.set(false));
            }
            if index + 1 >= limit {
                TRACE_ENABLED.store(false, Ordering::Release);
            }
        } else {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
    }
    #[cfg(not(feature = "allocation-instrumentation"))]
    ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
}

struct CountingSystem;

// SAFETY: Every operation is forwarded unchanged to System; the counter is
// observational only and does not change pointer, layout, or allocation behavior.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Forward the allocator contract and layout unchanged to System.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size(), false);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: The pointer and layout are passed back unchanged to System.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: Forward the original allocation, layout, and requested size.
        let replacement = unsafe { System.realloc(pointer, layout, new_size) };
        if !replacement.is_null() {
            #[cfg(feature = "allocation-instrumentation")]
            let should_record = !IN_TRACE.with(Cell::get);
            #[cfg(not(feature = "allocation-instrumentation"))]
            let should_record = true;
            if should_record {
                REALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
                record_allocation(new_size, true);
            }
        }
        replacement
    }
}

#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;
