use std::sync::Arc;

use super::id::RoutineId;

pub(crate) struct WakeNotifier {
    callback: Arc<dyn Fn(RoutineId) -> Result<(), String> + Send + Sync>,
}

impl WakeNotifier {
    pub(crate) fn new<F>(callback: F) -> Self
    where
        F: Fn(RoutineId) -> Result<(), String> + Send + Sync + 'static,
    {
        Self {
            callback: Arc::new(callback),
        }
    }

    pub(super) fn notify(&self, id: RoutineId) -> Result<(), String> {
        (self.callback)(id)
    }
}

impl std::fmt::Debug for WakeNotifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WakeNotifier")
            .finish_non_exhaustive()
    }
}
