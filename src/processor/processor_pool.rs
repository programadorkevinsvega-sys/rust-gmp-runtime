use super::ProcessorError;
use super::id::ProcessorId;
use super::implementation::Processor;
use std::num::NonZeroUsize;
use std::thread;

/// Collection of logical P resources mapped one-to-one to native workers.
#[derive(Debug)]
pub struct ProcessorPool {
    processors: Vec<Processor>,
}

impl ProcessorPool {
    /// Creates one Processor binding resource per requested worker.
    ///
    /// # Errors
    /// Returns an error if count is zero or allocation of the pool storage fails.
    pub fn new(count: usize) -> Result<Self, ProcessorError> {
        let count = NonZeroUsize::new(count).ok_or(ProcessorError::EmptyPool)?;
        Self::with_count(count)
    }

    /// Creates a pool sized to OS-reported logical parallelism.
    ///
    /// # Errors
    /// Returns an error if logical parallelism is unavailable or pool storage cannot be allocated.
    pub fn default_for_host() -> Result<Self, ProcessorError> {
        let count =
            thread::available_parallelism().map_err(ProcessorError::ParallelismUnavailable)?;
        Self::with_count(count)
    }

    fn with_count(count: NonZeroUsize) -> Result<Self, ProcessorError> {
        let mut processors = Vec::new();
        processors
            .try_reserve_exact(count.get())
            .map_err(ProcessorError::Allocation)?;
        for index in 0..count.get() {
            processors.push(Processor::new(ProcessorId::new(index)));
        }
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
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Processor> + '_ {
        self.processors.iter()
    }
}
