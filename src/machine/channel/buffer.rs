use std::collections::VecDeque;

pub(super) enum QueueBuffer<T> {
    Single(Option<T>),
    Multiple(VecDeque<T>),
    Empty,
}

impl<T> QueueBuffer<T> {
    pub(super) fn with_capacity(capacity: usize) -> Self {
        if capacity == 1 {
            Self::Single(None)
        } else {
            Self::Multiple(VecDeque::with_capacity(capacity))
        }
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Self::Single(value) => {
                if value.is_some() {
                    1
                } else {
                    0
                }
            },
            Self::Multiple(values) => values.len(),
            Self::Empty => 0,
        }
    }

    pub(super) fn push_back(&mut self, value: T) {
        match self {
            Self::Single(slot) => {
                debug_assert!(slot.is_none());
                *slot = Some(value);
            }
            Self::Multiple(values) => values.push_back(value),
            Self::Empty => unreachable!("closed channel cannot accept messages"),
        }
    }

    pub(super) fn pop_front(&mut self) -> Option<T> {
        match self {
            Self::Single(slot) => slot.take(),
            Self::Multiple(values) => values.pop_front(),
            Self::Empty => None,
        }
    }

    pub(super) fn take(&mut self) -> Self {
        std::mem::replace(self, Self::Empty)
    }
}
