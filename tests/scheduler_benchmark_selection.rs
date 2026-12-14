//! Tests for selecting a single scheduler benchmark cell.

#[path = "../benches/scheduler/measurement/filter.rs"]
mod filter;

#[test]
fn scheduler_benchmark_filters_task_and_worker_cells() -> Result<(), Box<dyn std::error::Error>> {
    let loads = vec![(32, "low"), (128, "medium"), (512, "high")];
    assert_eq!(filter::select_load_points(&loads, None)?, loads);
    assert_eq!(
        filter::select_load_points(&loads, Some(128))?,
        vec![(128, "medium")]
    );
    assert!(filter::select_load_points(&loads, Some(64)).is_err());
    let scale_loads = vec![
        (1_000, "1k"),
        (10_000, "10k"),
        (100_000, "100k"),
        (500_000, "500k"),
        (1_000_000, "1m"),
    ];
    assert_eq!(
        filter::select_load_points(&scale_loads, Some(1_000_000))?,
        vec![(1_000_000, "1m")]
    );

    let workers = vec![1, 2, 4];
    assert_eq!(filter::select_worker_counts(&workers, None)?, workers);
    assert_eq!(filter::select_worker_counts(&workers, Some(2))?, vec![2]);
    assert!(filter::select_worker_counts(&workers, Some(3)).is_err());
    assert_eq!(filter::parse_filter(None, "RUST_GMP_BENCH_TASKS")?, None);
    assert_eq!(
        filter::parse_filter(Some("128"), "RUST_GMP_BENCH_TASKS")?,
        Some(128)
    );
    assert!(filter::parse_filter(Some("0"), "RUST_GMP_BENCH_TASKS").is_err());
    assert!(filter::parse_filter(Some("invalid"), "RUST_GMP_BENCH_TASKS").is_err());
    Ok(())
}
