use std::error::Error;

use crate::queue::WorkItem;
use crate::routine::{Routine, RoutineMetadata};
use crate::stack::{StackConfig, StackManager};

use super::AdmissionQueues;

#[test]
fn scheduler_admission_owns_separate_global_and_injection_capacity() -> Result<(), Box<dyn Error>> {
    let admission = AdmissionQueues::new(1, 1)?;
    let stacks = StackManager::new(StackConfig::new(32 * 1024)?)?;
    let first = Routine::new(&stacks, RoutineMetadata::new())?;
    first.publish()?;
    let second = Routine::new(&stacks, RoutineMetadata::new())?;
    second.publish()?;
    admission.admit_global(WorkItem::without_payload(first))?;
    admission.admit_injection(WorkItem::without_payload(second))?;
    assert_eq!(admission.global_len()?, 1);
    assert_eq!(admission.injection_len()?, 1);
    assert!(admission.take_global()?.is_some());
    assert!(admission.take_injection()?.is_some());
    Ok(())
}
