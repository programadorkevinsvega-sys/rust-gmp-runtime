use super::super::{SchedulerError, SchedulerShared};

impl SchedulerShared {
    pub(super) fn queue_has_work(&self) -> Result<bool, SchedulerError> {
        let injection = self
            .admission
            .injection_len()
            .map_err(SchedulerError::Queue)?;
        let global = self.admission.global_len().map_err(SchedulerError::Queue)?;
        if injection > 0 || global > 0 {
            return Ok(true);
        }
        if self
            .continuations
            .has_work()
            .map_err(SchedulerError::Synchronization)?
        {
            return Ok(true);
        }
        for processor in self.processors.iter() {
            if processor
                .local_queue_len()
                .map_err(SchedulerError::Processor)?
                > 0
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
