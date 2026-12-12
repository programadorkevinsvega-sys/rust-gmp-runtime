//! Measures a real stackful ping-pong between two independently scheduled routines.
use std::error::Error;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Instant;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

const HANDOFFS: usize = 10_000;
const STACK_BYTES: usize = 64 * 1024;

fn percentile(values: &[u128], percentile: usize) -> u128 {
    if values.is_empty() {
        return 0;
    }
    values[(values.len() * percentile).div_ceil(100).saturating_sub(1)]
}

fn record_yield(latencies: &Mutex<Vec<u128>>) {
    let started = Instant::now();
    if ExecutionPermit::yield_current().is_err() {
        std::process::abort();
    }
    latencies
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(started.elapsed().as_nanos());
}

fn main() -> Result<(), Box<dyn Error>> {
    let handoffs = std::env::var("RUST_GMP_PING_PONG_HANDOFFS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(HANDOFFS);
    if handoffs == 0 {
        return Err("handoffs must be greater than zero".into());
    }

    let backend = StackBackend::go_inspired(StackConfig::new(STACK_BYTES)?)?;
    let scheduler = Scheduler::new(2, 16, 16, 16)?;
    let turn = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let latencies = Arc::new(Mutex::new(Vec::with_capacity(handoffs.saturating_mul(4))));

    let first = Routine::new_production(&backend, RoutineMetadata::new())?;
    let second = Routine::new_production(&backend, RoutineMetadata::new())?;
    first.publish()?;
    second.publish()?;

    let first_turn = Arc::clone(&turn);
    let first_completed = Arc::clone(&completed);
    let first_latencies = Arc::clone(&latencies);
    let mut first_item = WorkItem::new(first.clone(), move || {
        for _ in 0..handoffs {
            while first_turn.load(Ordering::Acquire) != 0 {
                record_yield(&first_latencies);
            }
            first_turn.store(1, Ordering::Release);
            record_yield(&first_latencies);
        }
        first_completed.fetch_add(1, Ordering::Release);
    });
    let first_join = first_item
        .take_completion_handle()
        .ok_or("first routine completion handle missing")?;

    let second_turn = Arc::clone(&turn);
    let second_completed = Arc::clone(&completed);
    let second_latencies = Arc::clone(&latencies);
    let mut second_item = WorkItem::new(second.clone(), move || {
        for _ in 0..handoffs {
            while second_turn.load(Ordering::Acquire) != 1 {
                record_yield(&second_latencies);
            }
            second_turn.store(0, Ordering::Release);
            record_yield(&second_latencies);
        }
        second_completed.fetch_add(1, Ordering::Release);
    });
    let second_join = second_item
        .take_completion_handle()
        .ok_or("second routine completion handle missing")?;

    let started = Instant::now();
    scheduler.submit(first_item)?;
    scheduler.submit(second_item)?;

    first_join.join()?;
    second_join.join()?;
    let elapsed = started.elapsed();

    if completed.load(Ordering::Acquire) != 2 {
        return Err(format!(
            "ping-pong completed {} routines, expected 2",
            completed.load(Ordering::Acquire)
        )
        .into());
    }
    if turn.load(Ordering::Acquire) != 0 {
        return Err("ping-pong ended with an invalid turn token".into());
    }

    let mut dispatch_latency_ns = latencies
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?
        .clone();
    dispatch_latency_ns.sort_unstable();
    let p50 = percentile(&dispatch_latency_ns, 50);
    let p95 = percentile(&dispatch_latency_ns, 95);
    let p99 = percentile(&dispatch_latency_ns, 99);
    let max = dispatch_latency_ns.last().copied().unwrap_or(0);
    let expected_dispatches = handoffs.saturating_mul(2).saturating_add(2);
    let dispatches = dispatch_latency_ns.len().saturating_add(2);
    if dispatches < expected_dispatches {
        return Err(format!(
            "dispatch count below required ping-pong handoffs: observed={dispatches} minimum={expected_dispatches}"
        )
        .into());
    }

    println!(
        "stackful_ping_pong backend=GoInspired routines=2 workers=2 handoffs_per_pair={handoffs} dispatches={dispatches} minimum_dispatches={expected_dispatches} elapsed_ns={} throughput_dispatches_per_sec={} dispatch_latency_samples={} dispatch_latency_p50_ns={p50} dispatch_latency_p95_ns={p95} dispatch_latency_p99_ns={p99} dispatch_latency_max_ns={max} worker_spin_iterations={}",
        elapsed.as_nanos(),
        (dispatches as u128).saturating_mul(1_000_000_000) / elapsed.as_nanos().max(1),
        dispatch_latency_ns.len(),
        std::env::var("RUST_GMP_WORKER_SPIN_ITERATIONS").unwrap_or_else(|_| "0".into()),
    );

    scheduler.shutdown()?;
    Ok(())
}
