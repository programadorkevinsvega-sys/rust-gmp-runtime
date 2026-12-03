//! Scheduler shutdown integration coverage.

use std::error::Error;
use std::sync::{Arc, Barrier, mpsc};

use crate::queue::WorkItem;
use crate::stack::{StackConfig, StackManager};

use super::published;

#[test]
fn shutdown_waits_for_in_flight_dispatch_before_stopping_workers() -> Result<(), Box<dyn Error>> {
    use std::sync::{Arc, Barrier, mpsc};

    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let scheduler = Arc::new(super::super::Scheduler::new(1, 2, 2, 2)?);
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));

    let task_entered = Arc::clone(&entered);
    let task_release = Arc::clone(&release);
    let item = WorkItem::new(published(&stacks)?, move || {
        task_entered.wait();
        task_release.wait();
    });
    scheduler.submit(item)?;

    let dispatch_scheduler = Arc::clone(&scheduler);
    let dispatch_thread = std::thread::spawn(move || dispatch_scheduler.dispatch_one());
    entered.wait();

    let (shutdown_sender, shutdown_receiver) = mpsc::channel();
    let shutdown_scheduler = Arc::clone(&scheduler);
    let shutdown_thread = std::thread::spawn(move || {
        let result = shutdown_scheduler.shutdown();
        drop(shutdown_sender.send(result));
    });

    assert!(shutdown_receiver.try_recv().is_err());
    release.wait();
    assert!(
        dispatch_thread
            .join()
            .map_err(|_| "dispatcher panicked")??
    );
    shutdown_thread
        .join()
        .map_err(|_| "shutdown thread panicked")?;
    assert!(shutdown_receiver.recv()?.is_ok());
    Ok(())
}
