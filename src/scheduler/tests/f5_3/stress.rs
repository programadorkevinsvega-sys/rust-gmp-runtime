use std::error::Error;

use super::published;
use crate::queue::WorkItem;
use crate::stack::{StackBackend, StackConfig};

#[test]
fn concurrent_producers_scale_without_losing_work_or_wakeups() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::time::Duration;

    const WORK_ITEMS: usize = 64;
    const PRODUCERS: usize = 4;
    const ITEMS_PER_PRODUCER: usize = WORK_ITEMS / PRODUCERS;

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::super::Scheduler::new(4, 32, 32, WORK_ITEMS)?);
    let runner_scheduler = Arc::clone(&scheduler);
    let runner = std::thread::spawn(move || runner_scheduler.run_until_shutdown());
    let (executed_tx, executed_rx) = mpsc::channel();

    let mut items = Vec::with_capacity(WORK_ITEMS);
    for _ in 0..WORK_ITEMS {
        let signal = executed_tx.clone();
        items.push(WorkItem::new(published(&stacks)?, move || {
            std::thread::sleep(Duration::from_micros(100));
            assert!(signal.send(()).is_ok());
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
            Err(join_error) => {
                drop(join_error);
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
    runner.join().map_err(|payload| {
        format!("blocking pump panicked: {}", super::panic_message(payload))
    })??;
    let snapshot = scheduler.metrics_snapshot()?;
    assert_eq!(snapshot.queues.total, 0);
    assert_eq!(snapshot.selected.injection, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.attempted, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.completed, WORK_ITEMS as u64);
    assert_eq!(snapshot.dispatches.failed, 0);
    assert_eq!(snapshot.dispatches_by_machine.len(), 4);
    let minimum = snapshot
        .dispatches_by_machine
        .iter()
        .min()
        .copied()
        .ok_or("scheduler reported no workers")?;
    let maximum = snapshot
        .dispatches_by_machine
        .iter()
        .max()
        .copied()
        .ok_or("scheduler reported no workers")?;
    assert!(minimum > 0, "balanced work left at least one worker idle");
    assert!(
        minimum >= 4 && maximum <= 32,
        "balanced work was unfairly concentrated: {:?}",
        snapshot.dispatches_by_machine
    );
    assert_eq!(snapshot.workers.wake_transitions, WORK_ITEMS as u64);
    assert_eq!(snapshot.workers.completed_dispatches, WORK_ITEMS as u64);
    Ok(())
}
