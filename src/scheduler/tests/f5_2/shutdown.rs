//! Scheduler shutdown integration coverage.

use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};

use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

use super::published;

#[test]
fn shutdown_waits_for_in_flight_dispatch_before_stopping_workers() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::super::Scheduler::new(1, 2, 2, 2)?);
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));

    let task_entered = Arc::clone(&entered);
    let task_release = Arc::clone(&release);
    let item = WorkItem::new(published(&stacks)?, move || {
        task_entered.wait();
        task_release.wait();
    });
    scheduler.submit(item)?;

    // Workers execute the submitted task without a caller-side dispatcher.
    entered.wait();

    let (shutdown_sender, shutdown_receiver) = mpsc::channel();
    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_thread = std::thread::spawn(move || {
        let result = shutdown_scheduler.shutdown();
        drop(shutdown_sender.send(result));
    });

    assert!(shutdown_receiver.try_recv().is_err());
    release.wait();
    shutdown_thread.join().map_err(|payload| {
        format!(
            "shutdown thread panicked: {}",
            super::panic_message(payload)
        )
    })?;
    assert!(shutdown_receiver.recv()?.is_ok());
    Ok(())
}

#[test]
fn shutdown_cancels_pending_items_from_every_queue() -> Result<(), Box<dyn Error>> {
    use std::time::{Duration, Instant};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::super::Scheduler::new(1, 2, 2, 2)?);
    let executions = Arc::new(AtomicUsize::new(0));
    let processor = scheduler
        .processor_ids()
        .next()
        .ok_or("processor missing")?;

    // Hold the sole worker in-flight while placing one item in each pending
    // source. Shutdown must cancel all three rather than race their execution.
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let task_entered = Arc::clone(&entered);
    let task_release = Arc::clone(&release);
    let mut blocker = WorkItem::new(published(&stacks)?, move || {
        task_entered.wait();
        task_release.wait();
    });
    let blocker_completion = blocker
        .take_completion_handle()
        .ok_or("blocker completion missing")?;
    scheduler.submit(blocker)?;
    entered.wait();

    let mut completions = Vec::new();
    let mut routines = Vec::new();
    for queue in 0..3 {
        let routine = published(&stacks)?;
        let observed = Arc::clone(&executions);
        let mut item = WorkItem::new(routine.clone(), move || {
            observed.fetch_add(1, Ordering::SeqCst);
        });
        completions.push(item.take_completion_handle().ok_or("completion missing")?);
        routines.push(routine);
        match queue {
            0 => scheduler.enqueue_local(processor, item)?,
            1 => scheduler.publish(item)?,
            _ => scheduler.submit(item)?,
        }
    }
    assert_eq!(scheduler.queued_len()?, 3);

    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_thread = std::thread::spawn(move || shutdown_scheduler.shutdown());
    let deadline = Instant::now() + Duration::from_secs(5);
    while scheduler.queued_len()? != 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(
        scheduler.queued_len()?,
        0,
        "shutdown did not drain all pending queues while the worker was blocked"
    );
    release.wait();
    assert!(blocker_completion.join().is_ok());
    shutdown_thread.join().map_err(|payload| {
        format!(
            "shutdown thread panicked: {}",
            super::panic_message(payload)
        )
    })??;

    assert_eq!(executions.load(Ordering::SeqCst), 0);
    for completion in completions {
        assert!(matches!(
            completion.join(),
            Err(crate::queue::WorkItemError::Cancelled(_))
        ));
    }
    for routine in routines {
        assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    }
    Ok(())
}

#[test]
fn dropping_scheduler_cancels_pending_work() -> Result<(), Box<dyn Error>> {
    use std::sync::mpsc;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 2, 2, 2)?;
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let task_entered = Arc::clone(&entered);
    let task_release = Arc::clone(&release);
    let blocker = WorkItem::new(published(&stacks)?, move || {
        task_entered.wait();
        task_release.wait();
    });
    scheduler.submit(blocker)?;
    entered.wait();

    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {});
    let completion = item.take_completion_handle().ok_or("completion missing")?;
    scheduler.submit(item)?;

    let (drop_started_tx, drop_started_rx) = mpsc::channel();
    let dropper = std::thread::spawn(move || {
        drop_started_tx
            .send(())
            .expect("drop-start receiver remains connected");
        drop(scheduler);
    });
    drop_started_rx.recv_timeout(std::time::Duration::from_secs(5))?;

    let (completion_tx, completion_rx) = mpsc::channel();
    let joiner = std::thread::spawn(move || {
        completion_tx
            .send(completion.join())
            .expect("completion receiver remains connected");
    });
    let cancelled = matches!(
        completion_rx.recv_timeout(std::time::Duration::from_secs(5)),
        Ok(Err(crate::queue::WorkItemError::Cancelled(_)))
    );
    // Always release the in-flight item before returning so a failing assertion
    // cannot strand a worker thread in the test process.
    release.wait();
    dropper
        .join()
        .map_err(|payload| format!("scheduler drop panicked: {}", super::panic_message(payload)))?;
    joiner.join().map_err(|payload| {
        format!(
            "completion joiner panicked: {}",
            super::panic_message(payload)
        )
    })?;
    assert!(cancelled, "dropping Scheduler must cancel pending work");
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[path = "shutdown_races.rs"]
mod races;
