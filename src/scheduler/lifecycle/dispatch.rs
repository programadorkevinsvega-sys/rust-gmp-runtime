use super::super::{Scheduler, SchedulerError};

pub(in crate::scheduler) struct ActiveDispatch<'scheduler> {
    scheduler: &'scheduler Scheduler,
}

impl Drop for ActiveDispatch<'_> {
    fn drop(&mut self) {
        if let Ok(mut lifecycle) = self.scheduler.lifecycle.lock() {
            lifecycle.active_dispatches = lifecycle.active_dispatches.saturating_sub(1);
            if lifecycle.active_dispatches == 0 {
                self.scheduler.idle.notify_all();
            }
        }
    }
}

impl Scheduler {
    pub(in crate::scheduler) fn begin_dispatch(
        &self,
    ) -> Result<ActiveDispatch<'_>, SchedulerError> {
        let mut lifecycle = self
            .lifecycle
            .lock()
            .map_err(|error| SchedulerError::Synchronization(error.to_string()))?;
        if lifecycle.closed {
            return Err(SchedulerError::Shutdown);
        }
        lifecycle.active_dispatches =
            lifecycle.active_dispatches.checked_add(1).ok_or_else(|| {
                SchedulerError::Synchronization("active dispatch counter overflow".into())
            })?;
        Ok(ActiveDispatch { scheduler: self })
    }
}
