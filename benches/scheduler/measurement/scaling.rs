use std::env;
use std::error::Error;

#[path = "filter.rs"]
mod filter;
pub(super) use filter::{select_load_points, select_worker_counts};

const SCALE_FLAG: &str = "RUST_GMP_RUN_SCHEDULER_SCALE";

pub(super) fn worker_counts(task_count: usize) -> Result<Vec<usize>, Box<dyn Error>> {
    let available = std::thread::available_parallelism()?.get().min(task_count);
    let mut counts = Vec::new();
    let mut count = 1usize;
    while count < available {
        counts.push(count);
        count = count.checked_mul(2).ok_or("worker count overflow")?;
    }
    if counts.last().copied() != Some(available) {
        counts.push(available);
    }
    Ok(counts)
}

pub(super) fn load_points() -> Vec<(usize, &'static str)> {
    if std::env::var_os(SCALE_FLAG).is_some() {
        vec![
            (1_000, "1k"),
            (10_000, "10k"),
            (100_000, "100k"),
            (500_000, "500k"),
            (1_000_000, "1m"),
        ]
    } else {
        vec![(32, "low"), (128, "medium"), (512, "high")]
    }
}

pub(super) fn sample_count(default: usize, scale: usize) -> usize {
    if std::env::var_os(SCALE_FLAG).is_some() {
        scale
    } else {
        default
    }
}

pub(super) fn optional_filter(name: &str) -> Result<Option<usize>, Box<dyn Error>> {
    match env::var(name) {
        Ok(value) => filter::parse_filter(Some(&value), name),
        Err(env::VarError::NotPresent) => filter::parse_filter(None, name),
        Err(error) => Err(Box::new(error)),
    }
}
