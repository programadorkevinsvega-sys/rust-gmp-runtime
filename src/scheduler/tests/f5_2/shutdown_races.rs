//! Admission/shutdown race tests for all scheduler queue paths.

use std::error::Error;
use std::sync::{Arc, Barrier};

use crate::queue::WorkItem;
use crate::scheduler::Scheduler;
use crate::stack::{StackBackend, StackConfig};

use super::published;

#[derive(Clone, Copy)]
enum AdmissionPath {
    Injection,
    Global,
    Local,
}

fn assert_admission_races_shutdown(path: AdmissionPath) -> Result<(), Box<dyn Error>> {
    for _ in 0..4 {
        let scheduler = Arc::new(Scheduler::new(1, 8, 8, 8)?);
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

        let admission = producer.join().map_err(|payload| {
            format!(
                "producer panicked: {}",
                super::super::panic_message(payload)
            )
        })?;
        shutdown.join().map_err(|payload| {
            format!(
                "shutdown thread panicked: {}",
                super::super::panic_message(payload)
            )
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
