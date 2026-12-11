use std::error::Error;

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::super::super::Scheduler;
use super::super::published;

#[test]
fn scheduler_repeatedly_migrates_a_stackful_continuation_without_moving_its_stack()
-> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::collections::HashSet;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };

    const YIELDS: usize = 256;
    let stacks = StackBackend::go_inspired(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(4, 64, 64, 64)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let (worker_sender, worker_receiver) = mpsc::channel();
    let observed_worker_sender = worker_sender.clone();
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_yield_errors = Arc::clone(&yield_errors);
    let channel_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_channel_errors = Arc::clone(&channel_errors);
    let stack_address = Arc::new(AtomicUsize::new(0));
    let observed_stack_address = Arc::clone(&stack_address);
    let mut item = WorkItem::new(routine.clone(), move || {
        let stack_local = 0x5a_u8;
        let address = (&stack_local as *const u8) as usize;
        let stack_canary = [0x9e37_79b9_7f4a_7c15_u64; 16];
        observed_stack_address.store(address, Ordering::Release);
        for _ in 0..YIELDS {
            let expected_fp =
                crate::context::abi_test_support::set_test_rounding_toward_zero();
            let worker = std::thread::current().id();
            if observed_worker_sender.send(worker).is_err() {
                match observed_channel_errors.lock() {
                    Ok(mut errors) => errors.push("worker identity channel closed".to_owned()),
                    Err(poison) => poison
                        .into_inner()
                        .push("worker identity channel closed".to_owned()),
                }
            }
            observed.fetch_add(1, Ordering::Relaxed);
            if let Err(error) = ExecutionPermit::yield_current() {
                match observed_yield_errors.lock() {
                    Ok(mut errors) => errors.push(error.to_string()),
                    Err(poison) => poison.into_inner().push(error.to_string()),
                }
            }
            assert_eq!((&stack_local as *const u8) as usize, address);
            let actual_fp = crate::context::abi_test_support::read_test_control_words();
            assert_eq!(
                actual_fp.0, expected_fp.0,
                "x87 control word must survive continuation migration"
            );
            assert_eq!(
                actual_fp.1 & 0xffc0,
                expected_fp.1 & 0xffc0,
                "MXCSR control bits must survive continuation migration"
            );
            assert_eq!(
                std::hint::black_box(stack_canary),
                [0x9e37_79b9_7f4a_7c15_u64; 16]
            );
        }
        let worker = std::thread::current().id();
        if observed_worker_sender.send(worker).is_err() {
            match observed_channel_errors.lock() {
                Ok(mut errors) => errors.push("worker sequence channel closed".to_owned()),
                Err(poison) => poison
                    .into_inner()
                    .push("worker sequence channel closed".to_owned()),
            }
        }
        observed.fetch_add(1, Ordering::Relaxed);
        assert_eq!((&stack_local as *const u8) as usize, address);
        assert_eq!(
            std::hint::black_box(stack_canary),
            [0x9e37_79b9_7f4a_7c15_u64; 16]
        );
    });
    let completion = item
        .take_completion_handle()
        .ok_or("stress completion handle missing")?;
    scheduler.submit(item)?;

    assert_eq!(scheduler.run_until_idle(YIELDS + 1)?, YIELDS + 1);
    assert!(completion.join().is_ok());
    let recorded_yield_errors = match yield_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_yield_errors.is_empty(),
        "migration yields returned errors: {recorded_yield_errors:?}"
    );
    let recorded_channel_errors = match channel_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_channel_errors.is_empty(),
        "migration channels returned errors: {recorded_channel_errors:?}"
    );
    assert_eq!(executions.load(Ordering::Relaxed), YIELDS + 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    assert_ne!(stack_address.load(Ordering::Acquire), 0);
    drop(worker_sender);
    let sequence = worker_receiver.iter().collect::<Vec<_>>();
    let distinct_workers = sequence.iter().copied().collect::<HashSet<_>>().len();
    assert!(
        distinct_workers >= 2,
        "the same suspended Routine must resume on a different native worker"
    );
    let migrations = sequence
        .windows(2)
        .filter(|pair| pair[0] != pair[1])
        .count();
    assert!(
        migrations >= YIELDS / 8,
        "expected repeated worker migration (at least 12.5% of dispatches), observed {migrations} migrations across {} dispatches",
        sequence.len()
    );
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.dispatches.attempted, (YIELDS + 1) as u64);
    let workers = scheduler.worker_snapshots()?;
    let recorded_migrations = workers
        .iter()
        .map(|worker| worker.migrated_dispatches)
        .sum::<u64>();
    assert_eq!(
        recorded_migrations, migrations as u64,
        "worker migration counters must match the observed continuation origin-to-destination transitions"
    );
    let mut expected_migration_matrix = vec![vec![0_u64; workers.len()]; workers.len()];
    for pair in sequence.windows(2).filter(|pair| pair[0] != pair[1]) {
        let origin = workers
            .iter()
            .position(|worker| worker.thread_id == Some(pair[0]))
            .ok_or("origin worker thread was absent from the worker snapshot")?;
        let destination = workers
            .iter()
            .position(|worker| worker.thread_id == Some(pair[1]))
            .ok_or("destination worker thread was absent from the worker snapshot")?;
        expected_migration_matrix[destination][origin] += 1;
    }
    let recorded_migration_matrix = workers
        .iter()
        .map(|worker| worker.migrations_from_workers.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        recorded_migration_matrix, expected_migration_matrix,
        "origin-to-destination counters must match every observed continuation transition"
    );
    assert!(
        workers
            .iter()
            .map(|worker| worker.execution_time_ns)
            .sum::<u64>()
            > 0,
        "worker snapshots must report routine execution time"
    );
    assert_eq!(metrics.queues.continuations, 0);
    scheduler.shutdown()?;
    Ok(())
}
