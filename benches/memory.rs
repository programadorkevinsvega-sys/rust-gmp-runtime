//! Compares live Go-inspired stack leases with an equal number of native threads.

use std::error::Error;
use std::sync::{Arc, Barrier};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use rust_gmp_runtime::stack::{GoInspiredStackManager, StackConfig};

const SAMPLE_COUNT: usize = 10;
const TASK_COUNT: usize = 64;
const STACK_SIZE: usize = 64 * 1024;

fn main() -> Result<(), Box<dyn Error>> {
    let manager = GoInspiredStackManager::new(StackConfig::new(STACK_SIZE)?)?;
    let mut cache = manager.processor_cache()?;
    let mut stack_samples = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        let started = Instant::now();
        let mut stacks = Vec::with_capacity(TASK_COUNT);
        for _ in 0..TASK_COUNT {
            stacks.push(manager.allocate_cached(&mut cache)?);
        }
        let elapsed = started.elapsed();
        let metrics = manager.metrics()?;
        stack_samples.push(elapsed);
        println!(
            "go-inspired-stack sample={sample} batch_ns={} ns_per_stack={} reserved={} accessible={} vmas={:?}",
            elapsed.as_nanos(),
            elapsed.as_nanos() / TASK_COUNT as u128,
            metrics.reserved_virtual_bytes,
            metrics.accessible_virtual_bytes,
            metrics
                .vma_snapshot
                .as_ref()
                .map(|snapshot| snapshot.current)
        );
        for stack in &mut stacks {
            stack.release_to_cache(&mut cache)?;
        }
        drop(stacks);
    }

    let mut thread_samples = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        let ready = Arc::new(Barrier::new(TASK_COUNT + 1));
        let release = Arc::new(Barrier::new(TASK_COUNT + 1));
        let started = Instant::now();
        let mut workers = Vec::with_capacity(TASK_COUNT);
        for _ in 0..TASK_COUNT {
            let ready = Arc::clone(&ready);
            let release = Arc::clone(&release);
            workers.push(Builder::new().spawn(move || {
                ready.wait();
                release.wait();
            })?);
        }
        ready.wait();
        let elapsed = started.elapsed();
        let metrics = manager.metrics()?;
        thread_samples.push(elapsed);
        println!(
            "native-thread sample={sample} batch_ns={} ns_per_thread={} go_inspired_reserved={} go_inspired_vmas={:?}",
            elapsed.as_nanos(),
            elapsed.as_nanos() / TASK_COUNT as u128,
            metrics.reserved_virtual_bytes,
            metrics
                .vma_snapshot
                .as_ref()
                .map(|snapshot| snapshot.current)
        );
        release.wait();
        join_workers(workers);
    }

    report_samples("go-inspired-stack", &mut stack_samples);
    report_samples("native-thread", &mut thread_samples);
    Ok(())
}

fn join_workers(workers: Vec<JoinHandle<()>>) {
    for worker in workers {
        match worker.join() {
            Ok(()) => {}
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

fn report_samples(label: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let median = samples[samples.len() / 2].as_nanos();
    let maximum = samples[samples.len() - 1].as_nanos();
    let minimum = samples[0].as_nanos();
    println!(
        "{label} summary samples={SAMPLE_COUNT} median_batch_ns={median} max_observed_ns={maximum} spread_ns={}",
        maximum - minimum
    );
}
