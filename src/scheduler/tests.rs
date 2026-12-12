use std::error::Error;
use std::time::Duration;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackBackend, StackConfig};

use super::AdmissionQueues;

fn published(stacks: &StackBackend) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn scheduler_admission_owns_separate_global_and_injection_capacity() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let first = published(&stacks)?;
    let second = published(&stacks)?;
    admission.admit_global(WorkItem::without_payload(first))?;
    admission.admit_injection(WorkItem::without_payload(second))?;
    assert_eq!(admission.global_len()?, 1);
    assert_eq!(admission.injection_len()?, 1);
    assert!(admission.take_global()?.is_some());
    assert!(admission.take_injection()?.is_some());
    Ok(())
}

#[test]
fn global_and_injection_overflow_return_the_original_work_item() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    admission.admit_global(WorkItem::without_payload(published(&stacks)?))?;
    admission.admit_injection(WorkItem::without_payload(published(&stacks)?))?;

    let global_rejection = admission.admit_global(WorkItem::without_payload(published(&stacks)?));
    let Err(global_rejection) = global_rejection else {
        return Err("global overflow did not reject the work item".into());
    };
    assert!(matches!(
        global_rejection.error(),
        QueueError::Full { capacity: 1 }
    ));
    assert_eq!(
        global_rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );

    let injection_rejection =
        admission.admit_injection(WorkItem::without_payload(published(&stacks)?));
    let Err(injection_rejection) = injection_rejection else {
        return Err("injection overflow did not reject the work item".into());
    };
    assert!(matches!(
        injection_rejection.error(),
        QueueError::Full { capacity: 1 }
    ));
    assert_eq!(
        injection_rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );
    Ok(())
}

#[test]
fn scheduler_claims_and_dispatches_one_shot_work_to_a_machine() -> Result<(), Box<dyn Error>> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
    assert_eq!(scheduler.worker_count(), 1);
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let (executed_tx, executed_rx) = std::sync::mpsc::sync_channel(1);
    let mut item = WorkItem::new(routine.clone(), move || {
        observed.fetch_add(1, Ordering::SeqCst);
        executed_tx.send(()).expect("execution receiver remains connected");
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle should be available")?;

    // No dispatch_one/run_until_idle call: publishing wakes a worker and it
    // selects, claims and executes this item autonomously.
    scheduler.submit(item)?;
    executed_rx.recv_timeout(Duration::from_secs(5))?;
    assert!(completion.join().is_ok());
    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    Ok(())
}

#[test]
fn scheduler_global_queue_dispatches_without_manual_pump() -> Result<(), Box<dyn Error>> {
    let stacks = StackBackend::production(StackConfig::new(32 * 1024)?)?;
    let scheduler = super::Scheduler::new(1, 4, 4, 4)?;
    let routine = published(&stacks)?;
    let (executed_tx, executed_rx) = std::sync::mpsc::sync_channel(1);
    let mut item = WorkItem::new(routine.clone(), move || {
        let _ = executed_tx.send(());
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle should be available")?;

    scheduler
        .publish(item)
        .map_err(|rejected| std::io::Error::other(rejected.error().to_string()))?;
    executed_rx.recv_timeout(Duration::from_secs(5))?;
    assert!(completion.join().is_ok());
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn scheduler_requeues_yields_once_and_migrates_continuations_between_workers()
-> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = super::Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_yield_errors = Arc::clone(&yield_errors);
    let (progress_tx, progress_rx) = std::sync::mpsc::channel();
    let mut item = WorkItem::new(routine.clone(), move || {
        for _ in 0..4 {
            let iteration = observed.fetch_add(1, Ordering::SeqCst) + 1;
            progress_tx
                .send(iteration)
                .expect("progress receiver remains connected while the routine runs");
            if iteration < 4 {
                if let Err(error) = ExecutionPermit::yield_current() {
                    match observed_yield_errors.lock() {
                        Ok(mut errors) => errors.push(error.to_string()),
                        Err(poison) => poison.into_inner().push(error.to_string()),
                    }
                }
            }
        }
    });
    let completion = item
        .take_completion_handle()
        .ok_or("completion handle missing")?;
    scheduler.submit(item)?;
    assert_eq!(progress_rx.recv_timeout(Duration::from_secs(5))?, 1);
    let duplicate = WorkItem::new(routine.clone(), || {});
    let Err(rejected) = scheduler.submit(duplicate) else {
        return Err("duplicate routine submission was accepted".into());
    };
    assert!(matches!(
        rejected.error(),
        QueueError::DuplicateRoutine(_) | QueueError::RoutineAlreadyStarted(_)
    ));

    for expected in 2..=4 {
        assert_eq!(
            progress_rx.recv_timeout(Duration::from_secs(5))?,
            expected,
            "worker did not autonomously resume the yielded continuation",
        );
    }
    assert!(completion.join().is_ok());
    let recorded_errors = match yield_errors.lock() {
        Ok(errors) => errors.clone(),
        Err(poison) => poison.into_inner().clone(),
    };
    assert!(
        recorded_errors.is_empty(),
        "cooperative scheduler yields returned errors: {recorded_errors:?}"
    );
    assert_eq!(executions.load(Ordering::SeqCst), 4);
    assert_eq!(routine.state()?, crate::routine::RoutineState::Dead);
    let metrics = scheduler.metrics_snapshot()?;
    assert_eq!(metrics.queues.continuations, 0);
    assert_eq!(metrics.dispatches.attempted, 4);
    assert!(metrics.selected.continuations >= 3);
    // Worker selection is concurrent: this pump-level aggregate is not a
    // deterministic proof of continuation migration. The dedicated stackful
    // migration stress test below verifies native worker changes directly.
    assert!(metrics.dispatches.attempted >= 4);
    scheduler.shutdown()?;
    Ok(())
}

#[test]
fn scheduler_for_host_uses_reported_parallelism() -> Result<(), Box<dyn Error>> {
    let expected_workers = std::thread::available_parallelism()?.get();
    let scheduler = super::Scheduler::for_host(1, 1, 1)?;

    assert_eq!(scheduler.worker_count(), expected_workers);
    scheduler.shutdown()?;
    Ok(())
}

#[path = "tests/f5_2.rs"]
mod f5_2;

#[path = "tests/f5_3.rs"]
mod f5_3;

#[path = "tests/f5_4.rs"]
mod f5_4;

#[path = "tests/stack_backend.rs"]
mod stack_backend;

#[path = "tests/waiting.rs"]
mod waiting;

#[path = "tests/worker_ingress.rs"]
mod worker_ingress;
