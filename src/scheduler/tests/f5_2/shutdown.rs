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
            .map_err(|payload| {
                format!("dispatcher panicked: {}", super::panic_message(payload))
            })??
    );
    shutdown_thread
        .join()
        .map_err(|payload| {
            format!("shutdown thread panicked: {}", super::panic_message(payload))
        })?;
    assert!(shutdown_receiver.recv()?.is_ok());
    Ok(())
}

#[test]
fn shutdown_cancels_pending_items_from_every_queue() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 2, 2, 2)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let processor = scheduler
        .processor_ids()
        .next()
        .ok_or("processor missing")?;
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
    scheduler.shutdown()?;
    assert_eq!(scheduler.queued_len()?, 0);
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
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::super::super::Scheduler::new(1, 2, 2, 2)?;
    let routine = published(&stacks)?;
    let mut item = WorkItem::new(routine.clone(), || {});
    let completion = item.take_completion_handle().ok_or("completion missing")?;
    scheduler.submit(item)?;

    drop(scheduler);

    assert!(matches!(
        completion.join(),
        Err(crate::queue::WorkItemError::Cancelled(_))
    ));
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[derive(Clone, Copy)]
enum AdmissionPath {
    Injection,
    Global,
    Local,
}

fn assert_admission_races_shutdown(path: AdmissionPath) -> Result<(), Box<dyn Error>> {
    for _ in 0..4 {
        let scheduler = Arc::new(super::super::super::Scheduler::new(1, 8, 8, 8)?);
        let processor = scheduler
            .processor_ids()
            .next()
            .ok_or("processor missing")?;
        let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
        let routine = published(&stacks)?;
        let mut item = WorkItem::new(routine.clone(), || {});
        let completion = item
            .take_completion_handle()
            .ok_or("completion handle missing")?;
        let gate = Arc::new(Barrier::new(2));

        let producer_scheduler = Arc::clone(&scheduler);
        let producer_gate = Arc::clone(&gate);
        let producer = std::thread::spawn(move || {
            producer_gate.wait();
            match path {
                AdmissionPath::Injection => producer_scheduler.submit(item),
                AdmissionPath::Global => producer_scheduler.publish(item),
                AdmissionPath::Local => producer_scheduler.enqueue_local(processor, item),
            }
        });

        let shutdown_scheduler = Arc::clone(&scheduler);
        let shutdown_gate = Arc::clone(&gate);
        let shutdown = std::thread::spawn(move || {
            shutdown_gate.wait();
            shutdown_scheduler.shutdown()
        });

        let admission = producer
            .join()
            .map_err(|payload| format!("producer panicked: {}", super::panic_message(payload)))?;
        shutdown
            .join()
            .map_err(|payload| {
                format!("shutdown thread panicked: {}", super::panic_message(payload))
            })??;

        match admission {
            Ok(()) => {
                assert!(matches!(
                    completion.join(),
                    Err(crate::queue::WorkItemError::Cancelled(_))
                ));
                assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
            }
            Err(rejection) => {
                assert!(matches!(
                    rejection.error(),
                    crate::queue::QueueError::AdmissionClosed
                ));
                let rejected_item = rejection.into_item();
                assert_eq!(
                    rejected_item.routine().state()?,
                    crate::routine::RoutineState::Runnable
                );
                drop(rejected_item);
                assert!(matches!(
                    completion.join(),
                    Err(crate::queue::WorkItemError::CompletionLost)
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn shutdown_race_with_submit_is_atomic() -> Result<(), Box<dyn Error>> {
    assert_admission_races_shutdown(AdmissionPath::Injection)
}

#[test]
fn shutdown_race_with_publish_is_atomic() -> Result<(), Box<dyn Error>> {
    assert_admission_races_shutdown(AdmissionPath::Global)
}

#[test]
fn shutdown_race_with_enqueue_local_is_atomic() -> Result<(), Box<dyn Error>> {
    assert_admission_races_shutdown(AdmissionPath::Local)
}
