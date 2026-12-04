use std::error::Error;

use crate::routine::{Routine, RoutineMetadata};
use crate::stack::StackManager;

fn published(stacks: &StackManager) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new(stacks, RoutineMetadata::new())?;
    routine.publish()?;
    Ok(routine)
}

#[path = "f5_3/metrics.rs"]
mod metrics;
#[path = "f5_3/notifications.rs"]
mod notifications;
#[path = "f5_3/parking.rs"]
mod parking;
#[path = "f5_3/stress.rs"]
mod stress;
