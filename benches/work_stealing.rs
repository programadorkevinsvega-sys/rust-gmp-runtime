//! Measures scheduler stealing with deliberately skewed local-queue loads.

use std::error::Error;

use rust_gmp_runtime::scheduler::Scheduler;
use rust_gmp_runtime::stack::{StackBackend, StackConfig};

#[path = "work_stealing/metrics.rs"]
mod metrics;
#[path = "work_stealing/reporting.rs"]
mod reporting;
#[path = "work_stealing/scenarios.rs"]
mod scenarios;

const SAMPLE_COUNT: usize = 10;
const TASK_COUNT: usize = 256;
const WORKERS: usize = 4;
const STACK_SIZE: usize = 64 * 1024;

fn main() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::go_inspired(StackConfig::new(STACK_SIZE)?)?;
    let scheduler = Scheduler::new(WORKERS, TASK_COUNT, TASK_COUNT, TASK_COUNT)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    if processors.len() != WORKERS {
        return Err(format!("expected {WORKERS} Processors, got {}", processors.len()).into());
    }
    println!(
        "work_stealing workers={WORKERS} tasks={TASK_COUNT} samples={SAMPLE_COUNT} scenarios=balanced,single_victim,90_10_skew,burst_100_0"
    );
    scenarios::run_scenario(
        "balanced",
        &[TASK_COUNT / WORKERS; WORKERS],
        &scheduler,
        &stacks,
        &processors,
    )?;
    scenarios::run_scenario(
        "single_victim",
        &[TASK_COUNT, 0, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    scenarios::run_scenario(
        "90_10_skew",
        &[TASK_COUNT - TASK_COUNT / 10, TASK_COUNT / 10, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    scenarios::run_scenario(
        "burst_100_0",
        &[TASK_COUNT, 0, 0, 0],
        &scheduler,
        &stacks,
        &processors,
    )?;
    scheduler.shutdown()?;
    Ok(())
}
