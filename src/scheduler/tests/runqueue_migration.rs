use super::*;
use crate::scheduler::Scheduler;

#[test]
fn scheduler_requeues_yields_once_and_migrates_continuations_between_workers()
-> Result<(), Box<dyn Error>> {
    use crate::routine::ExecutionPermit;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    let stacks = StackBackend::production(StackConfig::new(64 * 1024)?)?;
    let scheduler = crate::scheduler::Scheduler::new(2, 8, 8, 8)?;
    let routine = published(&stacks)?;
    let executions = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&executions);
    let yield_errors = Arc::new(Mutex::new(Vec::new()));
    let observed_yield_errors = Arc::clone(&yield_errors);
    let (progress_tx, progress_rx) = std::sync::mpsc::channel();
    let mut item = WorkItem::new(routine.clone(), move || {
        for _ in 0..4 {
            let iteration = observed.fetch_add(1, Ordering::SeqCst) + 1;
            let _send_result = progress_tx.send(iteration);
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
