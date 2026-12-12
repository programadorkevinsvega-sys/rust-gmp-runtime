//! Three independent production stackful lifecycle cycles with per-VMA snapshots.
use std::error::Error;

#[path = "support/memory_cycle.rs"]
mod memory_cycle;
#[path = "support/memory_watchdog.rs"]
mod memory_watchdog;
#[path = "support/process_memory.rs"]
mod process_memory;
#[path = "support/stack_idle.rs"]
mod stack_idle;
#[path = "support/vma_snapshot.rs"]
mod vma_snapshot;

use rust_gmp_runtime::stack::{GoInspiredStackManager, StackBackend, StackConfig};

const ROUTINES: usize = 1_000_000;
const CYCLES: usize = 3;
const WORKERS: usize = 4;

fn main() -> Result<(), Box<dyn Error>> {
    let count = std::env::var("RUST_GMP_MEMORY_CYCLE_ROUTINES")
        .map(|v| v.parse())
        .unwrap_or(Ok(ROUTINES))?;
    let stack = std::env::var("RUST_GMP_MEMORY_CYCLE_STACK_BYTES")
        .map(|v| v.parse())
        .unwrap_or(Ok(16 * 1024))?;
    if count == 0 || stack == 0 {
        return Err("routine and stack sizes must be nonzero".into());
    }
    let manager = GoInspiredStackManager::new(StackConfig::new(stack)?)?;
    let backend = StackBackend::GoInspired(manager.clone());
    let baseline = process_memory::snapshot();
    println!(
        "memory_audit backend=GoInspired cycles={CYCLES} routines={count} workers={WORKERS} stack_bytes={} baseline={baseline:?}",
        manager.stack_size()
    );
    let mut previous_post_purge: Option<process_memory::ProcessMemory> = None;
    let mut previous_vma_path: Option<String> = None;
    for cycle in 1..=CYCLES {
        memory_cycle::run_cycle(
            cycle,
            CYCLES,
            count,
            &manager,
            &backend,
            &mut previous_post_purge,
            &mut previous_vma_path,
        )?;
    }
    println!("memory_audit result=success cycles={CYCLES} routines_per_cycle={count}");
    Ok(())
}
