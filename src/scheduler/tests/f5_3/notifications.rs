use std::error::Error;

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn autonomous_workers_observe_publications_without_lost_wakeups() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(2, 4, 4, 4)?;
    let (executed_tx, executed_rx) = mpsc::channel();

    let first_signal = executed_tx.clone();
    let first = WorkItem::new(published(&stacks)?, move || {
        assert!(first_signal.send(1).is_ok());
    });
    scheduler.submit(first)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(1) {
        drop(scheduler.shutdown());
        return Err("autonomous workers did not execute the injection publication".into());
    }

    wait_until_workers_parked(&scheduler, Duration::from_secs(5))?;
    // Publish only after the worker pool is idle/parked to exercise a fresh wake.
    let second_signal = executed_tx.clone();
    let second = WorkItem::new(published(&stacks)?, move || {
        assert!(second_signal.send(2).is_ok());
    });
    scheduler.publish(second)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(2) {
        drop(scheduler.shutdown());
        return Err("autonomous workers lost the global publication wake-up".into());
    }

    let ingress_owner = scheduler
        .processor_ids()
        .next()
        .ok_or("worker ingress owner missing")?;
    let third_signal = executed_tx.clone();
    let third = WorkItem::new(published(&stacks)?, move || {
        assert!(third_signal.send(3).is_ok());
    });
    scheduler.enqueue_local(ingress_owner, third)?;
    if executed_rx.recv_timeout(Duration::from_secs(5)) != Ok(3) {
        drop(scheduler.shutdown());
        return Err("autonomous workers lost the worker-ingress publication wake-up".into());
    }

    wait_until_workers_parked(&scheduler, Duration::from_secs(5))?;
    scheduler.shutdown()?;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.dispatches.completed, 3);
    assert_eq!(snapshot.workers.wake_transitions, 3);
    assert_eq!(snapshot.workers.completed_dispatches, 3);
    assert_eq!(snapshot.selected.injection, 2);
    assert_eq!(snapshot.selected.global, 1);
    assert_eq!(snapshot.selected.local, 0);
    assert_eq!(snapshot.selected.stealing, snapshot.steals.successful);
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
        assert!(returned_tx.send(()).is_ok());
        result
    });

    scheduler.shutdown()?;
    returned_rx.recv_timeout(Duration::from_secs(5))?;
    runner.join().map_err(|payload| {
        format!("blocking pump panicked: {}", super::panic_message(payload))
    })??;
    Ok(())
}


fn wait_until_workers_parked(
    scheduler: &super::super::super::Scheduler,
    timeout: std::time::Duration,
) -> Result<(), Box<dyn Error>> {
    let expected_workers = scheduler.worker_snapshots()?.len();
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let snapshot = scheduler.metrics_snapshot()?;
        if snapshot.workers.parked == expected_workers
            && snapshot.queues.total == 0
        {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!(
                "worker pool did not return to idle: parked={} expected={} queued={}",
                snapshot.workers.parked,
                expected_workers,
                snapshot.queues.total
            )
            .into());
        }
        std::thread::yield_now();
    }
}
