use std::error::Error;

use crate::queue::{QueueError, WorkItem};
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

use super::AdmissionQueues;

fn published(stacks: &StackManager) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[test]
fn scheduler_admission_owns_separate_global_and_injection_capacity() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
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
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    admission.admit_global(WorkItem::without_payload(published(&stacks)?))?;
    admission.admit_injection(WorkItem::without_payload(published(&stacks)?))?;

    let global_rejection = admission
        .admit_global(WorkItem::without_payload(published(&stacks)?))
        .unwrap_err();
    assert!(matches!(
        global_rejection.error(),
        QueueError::Full { capacity: 1 }
    ));
    assert_eq!(
        global_rejection.into_item().routine().state()?,
        crate::routine::RoutineState::Runnable
    );

    let injection_rejection = admission
        .admit_injection(WorkItem::without_payload(published(&stacks)?))
        .unwrap_err();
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
