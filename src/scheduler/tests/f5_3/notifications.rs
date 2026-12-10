use std::error::Error;

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn blocking_pump_observes_publications_without_lost_wakeups() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::super::Scheduler::new(2, 4, 4, 4)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let runner = std::thread::spawn(move || runner_scheduler.run_until_shutdown());
    let (executed_tx, executed_rx) = mpsc::channel();

    let first_signal = executed_tx.clone();
    let first = WorkItem::new(published(&stacks)?, move || {
        let result = first_signal.send(1);
        assert!(result.is_ok(), "first execution signal failed: {result:?}");
    });
    scheduler.submit(first)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(1) {
        drop(scheduler.shutdown());
        drop(runner.join());
        return Err("blocking pump did not execute the injection publication".into());
    }

    // The runner may be returning from its finite pump or already waiting.
    // The lifecycle gate makes either interleaving safe.
    let second_signal = executed_tx.clone();
    let second = WorkItem::new(published(&stacks)?, move || {
        let result = second_signal.send(2);
        assert!(result.is_ok(), "second execution signal failed: {result:?}");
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
        let result = third_signal.send(3);
        assert!(result.is_ok(), "third execution signal failed: {result:?}");
    });
    scheduler.enqueue_local(processor, third)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(3) {
        drop(scheduler.shutdown());
        drop(runner.join());
        return Err("blocking pump lost the local publication wake-up".into());
    }

    scheduler.shutdown()?;
    runner.join().map_err(|payload| {
        format!("blocking pump panicked: {}", super::panic_message(payload))
    })??;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.dispatches.completed, 3);
    assert_eq!(snapshot.workers.wake_transitions, 3);
    assert_eq!(snapshot.workers.completed_dispatches, 3);
    assert_eq!(snapshot.selected.injection, 1);
    assert_eq!(snapshot.selected.global, 1);
    // Another worker may steal the locally published task before the owning
    // processor consumes it; both outcomes are valid scheduler behavior.
    assert_eq!(snapshot.selected.local + snapshot.selected.stealing, 1);
    assert_eq!(snapshot.queues.total, 0);
    Ok(())
}

#[test]
fn shutdown_releases_a_blocked_scheduler_pump() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    let scheduler = Arc::new(super::super::super::Scheduler::new(1, 2, 2, 2)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let (returned_tx, returned_rx) = mpsc::channel();
    let runner = std::thread::spawn(move || {
        let result = runner_scheduler.run_until_shutdown();
        let signal_result = returned_tx.send(());
        assert!(
            signal_result.is_ok(),
            "scheduler return signal failed: {signal_result:?}"
        );
        result
    });

    scheduler.shutdown()?;
    returned_rx.recv_timeout(Duration::from_secs(5))?;
    runner.join().map_err(|payload| {
        format!("blocking pump panicked: {}", super::panic_message(payload))
    })??;
    Ok(())
}
