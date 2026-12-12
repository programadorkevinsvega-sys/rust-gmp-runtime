use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(super) fn queue_has_work(&self) -> Result<bool, SchedulerError> {
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        if global > 0 {
            return Ok(true);
        }
        self.continuations
            .has_work()
            .map_err(SchedulerError::Synchronization)
    }
}
