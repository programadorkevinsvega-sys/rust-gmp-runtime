//! Measures actual stackful yield/resume through the production Scheduler.
//!
//! Unlike context_switching, each measured dispatch after the first resumes the
//! saved instruction pointer and stack of the same Routine.
#[path = "support/counting_allocator.rs"]
mod counting_allocator;
#[path = "support/resume_metrics.rs"]
mod resume_metrics;
#[path = "support/resume_report.rs"]
mod resume_report;
#[path = "support/stack_idle.rs"]
mod stack_idle;

use resume_metrics::{
    RESUME_GATE, ROUTINES_COMPLETED, ROUTINES_RESUMED, ROUTINES_STARTED, StackMetricsBaseline,
    percentile,
};
use std::error::Error;
use std::hint::black_box;
use std::sync::atomic::Ordering;

use rust_gmp_runtime::queue::WorkItem;
use rust_gmp_runtime::routine::{ExecutionPermit, Routine, RoutineMetadata};
use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

const DEFAULT_SAMPLES: usize = 101;
const DEFAULT_ROUTINES: usize = 1024;
const MAX_ROUTINES: usize = 100_000;
const YIELDS_PER_ROUTINE: usize = 32;
const STACK_BYTES: usize = 64 * 1024;
const WORKERS: usize = 4;

fn main() -> Result<(), Box<dyn Error>> {
    counting_allocator::configure_allocation_counting();
    #[cfg(feature = "allocation-instrumentation")]
    rust_gmp_runtime::metrics::allocation_instrumentation::configure(WORKERS)
        .map_err(std::io::Error::other)?;
    let logical_routines = std::env::var("RUST_GMP_YIELD_RESUME_ROUTINES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(DEFAULT_ROUTINES))?;
    if !(1..=MAX_ROUTINES).contains(&logical_routines) {
        return Err(format!("routine count must be in 1..={MAX_ROUTINES}").into());
    }
    let serial = match std::env::var("RUST_GMP_YIELD_RESUME_SERIAL") {
        Ok(value) if value == "1" => true,
        Ok(value) if value == "0" => false,
        Ok(value) => {
            return Err(format!("RUST_GMP_YIELD_RESUME_SERIAL must be 0 or 1, got {value}").into());
        }
        Err(std::env::VarError::NotPresent) => false,
        Err(error) => return Err(format!("could not read serial mode: {error}").into()),
    };
    let (routines, yields_per_routine) = if serial {
        (
            1,
            logical_routines
                .checked_mul(YIELDS_PER_ROUTINE)
                .ok_or("serial resume count overflows usize")?,
        )
    } else {
        (logical_routines, YIELDS_PER_ROUTINE)
    };

    let samples = std::env::var("RUST_GMP_BENCH_SAMPLES")
        .map(|value| value.parse::<usize>())
        .unwrap_or(Ok(DEFAULT_SAMPLES))?;
    if !(1..=DEFAULT_SAMPLES).contains(&samples) {
        return Err(format!("sample count must be in 1..={DEFAULT_SAMPLES}").into());
    }

    println!(
        "stackful_yield_resume arch={} os={} workers={WORKERS} routines={routines} logical_routines={logical_routines} yields_per_routine={yields_per_routine} serial={serial} stack_bytes={STACK_BYTES} samples={samples} workload=production_scheduler_resume",
        std::env::consts::ARCH,
        std::env::consts::OS
    );

    let mut ns_per_resume = Vec::with_capacity(samples);
    for sample in 0..samples {
        let manager = GoInspiredStackManager::new(StackConfig::new(STACK_BYTES)?)?;
        let backend = StackBackend::GoInspired(manager.clone());
        let scheduler = Scheduler::new(
            WORKERS,
            routines.saturating_add(8),
            routines.saturating_add(8),
            routines.saturating_add(8),
        )?;

        // Warm the same scheduler, worker stacks, allocator and continuation path.
        let warm_routine = Routine::new_production(&backend, RoutineMetadata::new())?;
        warm_routine.publish()?;
        let mut warm_item = WorkItem::new(warm_routine.clone(), || {
            for _ in 0..2 {
                if ExecutionPermit::yield_current().is_err() {
                    std::process::abort();
                }
            }
        });
        let warm_completion = warm_item
            .take_completion_handle()
            .ok_or("missing warm-up completion handle")?;
        scheduler.submit(warm_item)?;
        if scheduler.run_until_idle(3)? != 3 {
            return Err("stackful warm-up did not complete three dispatches".into());
        }
        warm_completion.join()?;
        drop(warm_routine);
        let stack_allocation_baseline = manager.metrics()?.allocations;

        ROUTINES_STARTED.store(0, Ordering::Relaxed);
        ROUTINES_RESUMED.store(0, Ordering::Relaxed);
        ROUTINES_COMPLETED.store(0, Ordering::Relaxed);
        RESUME_GATE.store(0, Ordering::Release);
        let mut completions = Vec::with_capacity(routines);
        for _ in 0..routines {
            let routine = Routine::new_production(&backend, RoutineMetadata::new())?;
            routine.publish()?;
            let mut item = WorkItem::new(routine, move || {
                while RESUME_GATE.load(Ordering::Acquire) < 1 {
                    std::hint::spin_loop();
                }
                ROUTINES_STARTED.fetch_add(1, Ordering::Release);
                if serial {
                    while RESUME_GATE.load(Ordering::Acquire) < 2 {
                        std::hint::spin_loop();
                    }
                }
                for yield_index in 0..yields_per_routine {
                    if ExecutionPermit::yield_current().is_err() {
                        std::process::abort();
                    }
                    ROUTINES_RESUMED.fetch_add(1, Ordering::Release);
                    if serial && yield_index + 1 < yields_per_routine {
                        let next_gate = yield_index + 3;
                        while RESUME_GATE.load(Ordering::Acquire) < next_gate {
                            std::hint::spin_loop();
                        }
                    }
                    black_box(());
                }
                ROUTINES_COMPLETED.fetch_add(1, Ordering::Release);
            });
            completions.push(
                item.take_completion_handle()
                    .ok_or("missing completion handle")?,
            );
            scheduler.submit(item)?;
        }

        let stack_syscall_baseline = manager.metrics()?;
        let baseline = StackMetricsBaseline {
            allocations: stack_allocation_baseline,
            mmap_calls: stack_syscall_baseline.mmap_calls,
            mprotect_calls: stack_syscall_baseline.mprotect_calls,
        };
        let ns_per_resume_sample = resume_metrics::measure_sample(
            &manager,
            completions,
            routines,
            sample,
            yields_per_routine,
            serial,
            baseline,
        )?;
        ns_per_resume.push(ns_per_resume_sample);

        scheduler.shutdown()?;
        let flushed_local_slots = backend.flush_current_thread_cache()?;
        println!(
            "stackful_yield_resume_cache_flush sample={sample} flushed_local_slots={flushed_local_slots}"
        );
    }

    ns_per_resume.sort_unstable();
    let p50 = percentile(&ns_per_resume, 50);
    let p95 = percentile(&ns_per_resume, 95);
    let p99 = percentile(&ns_per_resume, 99);
    let maximum = ns_per_resume[ns_per_resume.len() - 1];
    let minimum = ns_per_resume[0];
    println!(
        "stackful_yield_resume_summary unit=batch_ns_per_resume samples={samples} percentile_method=nearest_rank p50={p50} p95={p95} p99={p99} max_observed={maximum} min={minimum} spread={}",
        maximum - minimum
    );
    Ok(())
}
