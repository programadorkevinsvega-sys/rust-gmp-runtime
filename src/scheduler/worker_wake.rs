use std::fmt;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(super) struct WorkerWakeCallback(Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>);

impl fmt::Debug for WorkerWakeCallback {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("WorkerWakeCallback").finish()
    }
}

impl WorkerWakeCallback {
    pub(super) fn set(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        let mut slot = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = Some(callback);
    }

    pub(super) fn wake(&self) {
        let callback = self
            .0
            .lock()
            .ok()
            .and_then(|callback| callback.as_ref().map(Arc::clone));
        if let Some(callback) = callback {
            callback();
        }
    }
}
