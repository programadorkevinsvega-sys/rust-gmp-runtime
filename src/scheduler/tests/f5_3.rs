use std::error::Error;

use crate::queue::WorkItem;
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

fn published(stacks: &StackManager) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn parked_worker_wakes_executes_and_reports_consistent_metrics() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(1, 4, 4, 4)?;
    let initial = scheduler.metrics_snapshot()?;
    assert_eq!(initial.workers.parked, 1);
    assert_eq!(initial.workers.park_transitions, 1);
    assert_eq!(initial.workers.wake_transitions, 0);
    assert_eq!(initial.queues.total, 0);

    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let mut item = WorkItem::new(published(&stacks)?, move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;

    let queued = scheduler.metrics_snapshot()?;
    assert_eq!(queued.queues.injection, 1);
    assert_eq!(queued.queues.total, 1);
    assert_eq!(queued.dispatches.attempted, 0);

    assert!(scheduler.dispatch_one()?);
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);

    let completed = scheduler.metrics_snapshot()?;
    assert_eq!(completed.queues.total, 0);
    assert_eq!(completed.selected.injection, 1);
    assert_eq!(completed.dispatches.attempted, 1);
    assert_eq!(completed.dispatches.completed, 1);
    assert_eq!(completed.dispatches.failed, 0);
    assert_eq!(completed.dispatches_by_machine, vec![1]);
    assert_eq!(completed.workers.parked, 1);
    assert_eq!(completed.workers.park_transitions, 2);
    assert_eq!(completed.workers.wake_transitions, 1);
    assert_eq!(completed.workers.completed_dispatches, 1);
    Ok(())
}

#[test]
fn idle_scheduler_does_not_generate_worker_wakeups() -> Result<(), Box<dyn Error>> {
    let scheduler = super::super::Scheduler::new(2, 2, 2, 2)?;
    for _ in 0..16 {
        assert!(!scheduler.dispatch_one()?);
    }
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.workers.parked, 2);
    assert_eq!(snapshot.workers.wake_transitions, 0);
    assert_eq!(snapshot.workers.park_transitions, 2);
    assert_eq!(snapshot.dispatches.attempted, 0);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}

#[test]
fn shutdown_wakes_and_joins_parked_workers() -> Result<(), Box<dyn Error>> {
    let scheduler = super::super::Scheduler::new(2, 2, 2, 2)?;
    scheduler.shutdown()?;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.workers.parked, 0);
    assert_eq!(snapshot.workers.stopping_or_terminated, 2);
    assert_eq!(snapshot.workers.wake_transitions, 0);
    Ok(())
}

#[test]
fn blocking_pump_observes_publications_without_lost_wakeups() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::Scheduler::new(2, 4, 4, 4)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let runner = std::thread::spawn(move || runner_scheduler.run_until_shutdown());
    let (executed_tx, executed_rx) = mpsc::channel();

    let first_signal = executed_tx.clone();
    let first = WorkItem::new(published(&stacks)?, move || {
        drop(first_signal.send(1));
    });
    scheduler.submit(first)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(1) {
        drop(scheduler.shutdown());
        drop(runner.join());
        return Err("blocking pump did not execute the injection publication".into());
    }

    // The runner may be returning from its first finite pump or already
    // waiting. The lifecycle gate makes either interleaving safe.
    let second_signal = executed_tx.clone();
    let second = WorkItem::new(published(&stacks)?, move || {
        drop(second_signal.send(2));
    });
    scheduler.publish(second)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(2) {
        drop(scheduler.shutdown());
        drop(runner.join());
        return Err("blocking pump lost the global publication wake-up".into());
    }

    let processor = scheduler
        .processor_ids()
        .next()
        .ok_or("processor missing")?;
    let third_signal = executed_tx.clone();
    let third = WorkItem::new(published(&stacks)?, move || {
        drop(third_signal.send(3));
    });
    scheduler.enqueue_local(processor, third)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(3) {
        drop(scheduler.shutdown());
        drop(runner.join());
        return Err("blocking pump lost the local publication wake-up".into());
    }

    scheduler.shutdown()?;
    runner.join().map_err(|_| "blocking pump panicked")??;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.dispatches.completed, 3);
    assert_eq!(snapshot.workers.wake_transitions, 3);
    assert_eq!(snapshot.workers.completed_dispatches, 3);
    assert_eq!(snapshot.selected.injection, 1);
    assert_eq!(snapshot.selected.global, 1);
    assert_eq!(snapshot.selected.local, 1);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}

#[test]
fn metrics_distinguish_all_four_scheduler_sources() -> Result<(), Box<dyn Error>> {
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::Scheduler::new(2, 4, 4, 4)?;
    let processors = scheduler.processor_ids().collect::<Vec<_>>();
    let local_owner = *processors.first().ok_or("local Processor missing")?;

    scheduler.enqueue_local(
        local_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    scheduler.submit(WorkItem::without_payload(published(&stacks)?))?;
    scheduler.publish(WorkItem::without_payload(published(&stacks)?))?;

    let queued = scheduler.metrics_snapshot()?;
    assert_eq!(queued.queues.local, vec![1, 0]);
    assert_eq!(queued.queues.injection, 1);
    assert_eq!(queued.queues.global, 1);
    assert_eq!(queued.queues.total, 3);

    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);
    assert!(scheduler.dispatch_one()?);

    // Three selections rotate the next source to stealing and the next
    // Processor to index 1, making Processor 0 the deterministic victim.
    scheduler.enqueue_local(
        local_owner,
        WorkItem::without_payload(published(&stacks)?),
    )?;
    assert!(scheduler.dispatch_one()?);

    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.selected.local, 1);
    assert_eq!(snapshot.selected.injection, 1);
    assert_eq!(snapshot.selected.global, 1);
    assert_eq!(snapshot.selected.stealing, 1);
    assert_eq!(snapshot.dispatches.attempted, 4);
    assert_eq!(snapshot.dispatches.completed, 4);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.dispatches_by_machine.iter().sum::<u64>(), 4);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}

#[test]
fn shutdown_releases_a_blocked_scheduler_pump() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    let scheduler = Arc::new(super::super::Scheduler::new(1, 2, 2, 2)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let (returned_tx, returned_rx) = mpsc::channel();
    let runner = std::thread::spawn(move || {
        let result = runner_scheduler.run_until_shutdown();
        drop(returned_tx.send(()));
        result
    });

    scheduler.shutdown()?;
    returned_rx.recv_timeout(Duration::from_secs(5))?;
    runner.join().map_err(|_| "blocking pump panicked")??;
    Ok(())
}

#[test]
fn concurrent_producers_scale_without_losing_work_or_wakeups() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    const WORK_ITEMS: usize = 64;
    const PRODUCERS: usize = 4;
    const ITEMS_PER_PRODUCER: usize = WORK_ITEMS / PRODUCERS;

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::Scheduler::new(4, 32, 32, WORK_ITEMS)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let runner = std::thread::spawn(move || runner_scheduler.run_until_shutdown());
    let (executed_tx, executed_rx) = mpsc::channel();

    let mut items = Vec::with_capacity(WORK_ITEMS);
    for _ in 0..WORK_ITEMS {
        let signal = executed_tx.clone();
        items.push(WorkItem::new(published(&stacks)?, move || {
            drop(signal.send(()));
        }));
    }

    let mut producers = Vec::with_capacity(PRODUCERS);
    let mut pending = items.into_iter();
    for _ in 0..PRODUCERS {
        let batch = pending
            .by_ref()
            .take(ITEMS_PER_PRODUCER)
            .collect::<Vec<_>>();
        let producer_scheduler = Arc::clone(&scheduler);
        producers.push(std::thread::spawn(move || {
            for item in batch {
                if producer_scheduler.submit(item).is_err() {
                    return false;
                }
            }
            true
        }));
    }

    for producer in producers {
        match producer.join() {
            Ok(true) => {}
            Ok(false) => {
                drop(scheduler.shutdown());
                drop(runner.join());
                return Err("scheduler rejected work during concurrent publication".into());
            }
            Err(_) => {
                drop(scheduler.shutdown());
                drop(runner.join());
                return Err("producer panicked during concurrent publication".into());
            }
        }
    }

    for _ in 0..WORK_ITEMS {
        if executed_rx.recv_timeout(Duration::from_secs(5)).is_err() {
            drop(scheduler.shutdown());
            drop(runner.join());
            return Err("blocking pump lost work under concurrent publication".into());
        }
    }

    scheduler.shutdown()?;
    runner.join().map_err(|_| "blocking pump panicked")??;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.queues.total, 0);
    assert_eq!(snapshot.selected.injection, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.attempted, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.completed, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.dispatches_by_machine, vec![16, 16, 16, 16]);
    assert_eq!(snapshot.workers.wake_transitions, WORK_ITEMS as u64);
    assert_eq!(snapshot.workers.completed_dispatches, WORK_ITEMS as u64);
    Ok(())
}
