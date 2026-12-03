use super::ProcessorError;
use super::id::ProcessorId;
use super::implementation::Processor;
use std::num::NonZeroUsize;
use std::thread;

/// Configurable collection of Processor execution capacities.
#[derive(Debug)]
pub struct ProcessorPool {
    processors: Vec<Processor>,
}
impl ProcessorPool {
    /// Creates a pool with the requested number of Processors and default local queue capacity.
    ///
    /// # Errors
    /// Returns an error if count is zero.
    pub fn new(count: usize) -> Result<Self, ProcessorError> {
        Self::new_with_queue_capacity(count, 1024)
    }
    /// Creates a pool with explicit Processor count and per-Processor queue capacity.
    ///
    /// # Errors
    /// Returns an error if either capacity is zero.
    pub fn new_with_queue_capacity(
        count: usize,
        queue_capacity: usize,
    ) -> Result<Self, ProcessorError> {
        let count = NonZeroUsize::new(count).ok_or(ProcessorError::EmptyPool)?;
        if queue_capacity == 0 {
            return Err(ProcessorError::Queue(
                crate::queue::QueueError::InvalidCapacity,
            ));
        }
        Self::with_count(count, queue_capacity)
    }
    /// Creates a pool sized to OS-reported logical parallelism and default local queue capacity.
    ///
    /// # Errors
    /// Returns an error if logical parallelism is unavailable.
    pub fn default_for_host() -> Result<Self, ProcessorError> {
        let count =
            thread::available_parallelism().map_err(ProcessorError::ParallelismUnavailable)?;
        Self::with_count(count, 1024)
    }
    fn with_count(count: NonZeroUsize, queue_capacity: usize) -> Result<Self, ProcessorError> {
        let processors = (0..count.get())
            .map(|index| {
                Processor::new(ProcessorId::new(index), queue_capacity)
                    .map_err(ProcessorError::Queue)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { processors })
    }
    /// Returns the number of Processors in this pool.
    pub fn len(&self) -> usize {
        self.processors.len()
    }
    /// Returns whether this pool contains no Processors.
    pub fn is_empty(&self) -> bool {
        self.processors.is_empty()
    }
    /// Returns a Processor by its pool-local identifier.
    pub fn get(&self, id: ProcessorId) -> Option<&Processor> {
        self.processors.get(id.index())
    }
    /// Returns stable identifiers in pool-local index order.
    pub(crate) fn ids(&self) -> impl ExactSizeIterator<Item = ProcessorId> + '_ {
        self.processors.iter().map(Processor::id)
    }
    /// Iterates over Processors in stable pool-local index order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Processor> {
        self.processors.iter()
    }
}
