//! Queue selection, bounded stealing, and one-shot dispatch policy.

use std::sync::atomic::Ordering;

use crate::metrics::QueueSource;
use crate::queue::WorkItem;

mod completion;
mod continuations;
mod dispatch;

use super::{Scheduler, SchedulerError};

impl Scheduler {
    pub(super) fn take_next_work(&self) -> Result<Option<WorkItem>, SchedulerError> {
        self.process_wakeups()?;
        let local_index =
            self.next_processor.fetch_add(1, Ordering::Relaxed) % self.machine_ids.len();
        let source_start = self.next_source.fetch_add(1, Ordering::Relaxed) % 5;

        // Rotate the first-choice source so sustained external injection cannot
        // indefinitely starve global or Processor-local work.
        for offset in 0..5 {
            match (source_start + offset) % 5 {
                0 => {
                    if let Some(processor) = self.processors.iter().nth(local_index) {
                        if let Some(item) = processor
                            .take_scheduled_work_item()
                            .map_err(SchedulerError::Processor)?
                        {
                            self.stats.selected(QueueSource::Local);
                            return Ok(Some(item));
                        }
                    }
                }
                1 => {
                    if let Some(item) = self
                        .admission
                        .take_injection()
                        .map_err(SchedulerError::Queue)?
                    {
                        self.stats.selected(QueueSource::Injection);
                        return Ok(Some(item));
                    }
                }
                2 => {
                    if let Some(item) = self
                        .admission
                        .take_global()
                        .map_err(SchedulerError::Queue)?
                    {
                        self.stats.selected(QueueSource::Global);
                        return Ok(Some(item));
                    }
                }
                3 => {
                    // Bounded stealing: inspect each other Processor at most once
                    // and move one item; no queue lock survives this operation.
                    for victim_offset in 1..self.processors.len() {
                        let victim_index = (local_index + victim_offset) % self.processors.len();
                        let victim = self.processors.iter().nth(victim_index).ok_or_else(|| {
                            SchedulerError::Synchronization(
                                "Processor pool index changed unexpectedly".into(),
                            )
                        })?;
                        self.stats.steal_attempted();
                        match victim.steal_work_item() {
                            Ok(Some(item)) => {
                                self.stats.steal_successful();
                                self.stats.selected(QueueSource::Stealing);
                                return Ok(Some(item));
                            }
                            Ok(None) => self.stats.steal_failed(),
                            Err(error) => {
                                self.stats.steal_failed();
                                return Err(SchedulerError::Processor(error));
                            }
                        }
                    }
                }
                4 => {
                    if let Some(item) = self.take_continuation()? {
                        self.stats.selected(QueueSource::Continuation);
                        return Ok(Some(item));
                    }
                }
                _ => unreachable!("source index is reduced modulo five"),
            }
        }
        Ok(None)
    }
}
