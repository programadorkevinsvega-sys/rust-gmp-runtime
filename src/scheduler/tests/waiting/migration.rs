use super::super::super::Scheduler;
use super::super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};
use std::error::Error;
#[test]
fn scheduler_migrates_continuations_under_sustained_four_worker_load() -> Result<(), Box<dyn Error>>
{
    use crate::routine::ExecutionPermit;
    use std::collections::HashSet;
    use std::sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    const WORKERS: usize = 4;
    const ROUTINES: usize = WORKERS;
    const YIELDS_PER_ROUTINE: usize = 256;
    const TOTAL_DISPATCHES: usize = ROUTINES * (YIELDS_PER_ROUTINE + 1);
    let stacks = StackBackend::go_inspired(StackConfig::new(64 * 1024)?)?;
    let scheduler = Scheduler::new(WORKERS, 64, 64, 64)?;
    let initial_workers = scheduler.worker_snapshots()?;
    let start_barrier = Arc::new(Barrier::new(WORKERS));
    let events = Arc::new(Mutex::new(Vec::with_capacity(TOTAL_DISPATCHES)));
    let executions = Arc::new(AtomicUsize::new(0));
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let mut routines = Vec::with_capacity(ROUTINES);
    let mut completions = Vec::with_capacity(ROUTINES);
    for routine_index in 0..ROUTINES {
        let routine = published(&stacks)?;
        let observed_barrier = Arc::clone(&start_barrier);
        let observed_events = Arc::clone(&events);
        let observed_executions = Arc::clone(&executions);
        let observed_errors = Arc::clone(&yield_errors);
        let mut item = WorkItem::new(routine.clone(), move || {
            // Occupy all four native workers before allowing any routine to
            // yield. This creates real concurrent demand rather than a single
            // routine repeatedly being handed back to an otherwise idle pool.
            observed_barrier.wait();
            let stack_local = 0x5a_u8;
            let stack_address = (&stack_local as *const u8) as usize;
            let stack_canary = [0x9e37_79b9_7f4a_7c15_u64; 16];
            for _ in 0..YIELDS_PER_ROUTINE {
                let expected_fp = crate::context::abi_test_support::set_test_rounding_toward_zero();
                let worker = std::thread::current().id();
                match observed_events.lock() {
                    Ok(mut events) => events.push((routine_index, worker)),
                    Err(poison) => poison.into_inner().push((routine_index, worker)),
                }
                observed_executions.fetch_add(1, Ordering::Relaxed);
                if let Err(error) = ExecutionPermit::yield_current() {
                    match observed_errors.lock() {
                        Ok(mut errors) => errors.push(error.to_string()),
                        Err(poison) => poison.into_inner().push(error.to_string()),
                    }
                }
                assert_eq!(
                    (&stack_local as *const u8) as usize,
                    stack_address,
                    "the stack address must remain stable across migration"
                );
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
            observed_events
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push((routine_index, std::thread::current().id()));
            observed_executions.fetch_add(1, Ordering::Relaxed);
            assert_eq!((&stack_local as *const u8) as usize, stack_address);
            assert_eq!(
                std::hint::black_box(stack_canary),
                [0x9e37_79b9_7f4a_7c15_u64; 16]
            );
        });
        completions.push(
            item.take_completion_handle()
                .ok_or("migration completion handle missing")?,
        );
        scheduler.submit(item)?;
        routines.push(routine);
    }
    assert_eq!(
        scheduler.run_until_idle(TOTAL_DISPATCHES)?,
        TOTAL_DISPATCHES
    );
    for completion in completions {
        assert!(completion.join().is_ok());
    }
    let recorded_errors = match yield_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "migration yields returned errors: {recorded_errors:?}"
    );
    assert_eq!(executions.load(Ordering::Relaxed), TOTAL_DISPATCHES);
    for routine in routines {
        assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    }
    let events = match events.lock() {
        Ok(events) => events.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert_eq!(events.len(), TOTAL_DISPATCHES);
    let mut workers_by_routine = vec![Vec::with_capacity(YIELDS_PER_ROUTINE + 1); ROUTINES];
    for (routine_index, worker) in events {
        workers_by_routine[routine_index].push(worker);
    }
    let mut distinct_workers = HashSet::new();
    let mut migrations = 0usize;
    for (routine_index, sequence) in workers_by_routine.iter().enumerate() {
        assert_eq!(
            sequence.len(),
            YIELDS_PER_ROUTINE + 1,
            "routine {routine_index} did not execute every continuation"
        );
        distinct_workers.extend(sequence.iter().copied());
        migrations += sequence
            .windows(2)
            .filter(|pair| pair[0] != pair[1])
            .count();
    }
    assert_eq!(
        distinct_workers.len(),
        WORKERS,
        "the sustained workload must occupy all four native workers"
    );
    let original_threshold = TOTAL_DISPATCHES.div_ceil(8);
    assert!(
        migrations >= original_threshold,
        "required at least 12.5% real migrations ({original_threshold}); observed {migrations} across {TOTAL_DISPATCHES} dispatches"
    );
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.dispatches.attempted, TOTAL_DISPATCHES as u64);
    assert_eq!(metrics.queues.continuations, 0);
    let workers = scheduler.worker_snapshots()?;
    let dispatches_by_worker = workers
        .iter()
        .zip(&initial_workers)
        .map(|(after, before)| {
            after
                .completed_dispatches
                .saturating_sub(before.completed_dispatches)
        })
        .collect::<Vec<_>>();
    let execution_time_ns_by_worker = workers
        .iter()
        .zip(&initial_workers)
        .map(|(after, before)| {
            after
                .execution_time_ns
                .saturating_sub(before.execution_time_ns)
        })
        .collect::<Vec<_>>();
    let total_worker_dispatches = dispatches_by_worker.iter().sum::<u64>();
    let mean_dispatches = total_worker_dispatches as f64 / WORKERS as f64;
    let dispatch_stddev = (dispatches_by_worker
        .iter()
        .map(|count| (*count as f64 - mean_dispatches).powi(2))
        .sum::<f64>()
        / WORKERS as f64)
        .sqrt();
    let dispatch_cv = dispatch_stddev / mean_dispatches.max(1.0);
    let minimum_dispatches = dispatches_by_worker.iter().copied().min().unwrap_or(0);
    let maximum_dispatches = dispatches_by_worker.iter().copied().max().unwrap_or(0);
    let steal_attempts_by_worker = workers
        .iter()
        .zip(&initial_workers)
        .map(|(after, before)| after.steal_attempts.saturating_sub(before.steal_attempts))
        .collect::<Vec<_>>();
    let steal_successes_by_worker = workers
        .iter()
        .zip(&initial_workers)
        .map(|(after, before)| after.steal_successes.saturating_sub(before.steal_successes))
        .collect::<Vec<_>>();
    let stolen_items_by_worker = workers
        .iter()
        .zip(&initial_workers)
        .map(|(after, before)| after.stolen_work_items.saturating_sub(before.stolen_work_items))
        .collect::<Vec<_>>();
    println!(
        "stackful_migration_balance dispatches_by_worker={dispatches_by_worker:?} execution_time_ns_by_worker={execution_time_ns_by_worker:?} dispatch_stddev={dispatch_stddev:.3} dispatch_cv={dispatch_cv:.4} min_dispatches={minimum_dispatches} max_dispatches={maximum_dispatches} steal_attempts_by_worker={steal_attempts_by_worker:?} steal_successes_by_worker={steal_successes_by_worker:?} stolen_work_items_by_worker={stolen_items_by_worker:?}"
    );
    assert!(
        minimum_dispatches > 0 && maximum_dispatches <= minimum_dispatches.saturating_mul(2),
        "sustained four-worker continuation load is unbalanced: dispatches_by_worker={dispatches_by_worker:?}, stddev={dispatch_stddev:.3}, CV={dispatch_cv:.4}, min={minimum_dispatches}, max={maximum_dispatches}"
    );
    let recorded_migrations = workers
        .iter()
        .map(|worker| worker.migrated_dispatches)
        .sum::<u64>();
    assert_eq!(
        recorded_migrations, migrations as u64,
        "worker migration counters must match observed per-routine transitions"
    );
    let mut expected_migration_matrix = vec![vec![0_u64; workers.len()]; workers.len()];
    for sequence in &workers_by_routine {
        for pair in sequence.windows(2).filter(|pair| pair[0] != pair[1]) {
            let origin = workers
                .iter()
                .position(|worker| worker.thread_id == Some(pair[0]))
                .ok_or("origin worker thread was absent from worker snapshots")?;
            let destination = workers
                .iter()
                .position(|worker| worker.thread_id == Some(pair[1]))
                .ok_or("destination worker thread was absent from worker snapshots")?;
            expected_migration_matrix[destination][origin] += 1;
        }
    }
    let recorded_migration_matrix = workers
        .iter()
        .map(|worker| worker.migrations_from_workers.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        recorded_migration_matrix, expected_migration_matrix,
        "origin-to-destination counters must match observed continuation transitions"
    );
    let steal_attempts = workers
        .iter()
        .map(|worker| worker.steal_attempts)
        .sum::<u64>();
    let workers_with_steal_attempts = workers
        .iter()
        .filter(|worker| worker.steal_attempts > 0)
        .count();
    assert!(
        steal_attempts > 0 && workers_with_steal_attempts >= 2,
        "all workers need genuine stealing opportunities; attempts={steal_attempts}, participating_workers={workers_with_steal_attempts}"
    );
    assert!(
        workers
            .iter()
            .map(|worker| worker.execution_time_ns)
            .sum::<u64>()
            > 0,
        "worker snapshots must report routine execution time"
    );
    Ok(scheduler.shutdown()?)
}
