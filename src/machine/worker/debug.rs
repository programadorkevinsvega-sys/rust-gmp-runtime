use super::Worker;

impl std::fmt::Debug for Worker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Worker")
            .field("id", &self.id)
            .field("control", &self.control)
            .field("joinable", &self.join.is_some())
            .finish_non_exhaustive()
    }
}
