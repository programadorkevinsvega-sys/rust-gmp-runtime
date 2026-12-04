use std::error::Error;

use crate::routine::{Routine, RoutineMetadata};
use crate::stack::StackBackend;

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_owned()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn published(stacks: &StackBackend) -> Result<Routine, Box<dyn Error>> {
    let routine = Routine::new_production(stacks, RoutineMetadata::new())?;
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
