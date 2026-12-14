use super::Admission;
use crate::stack::{
    GoInspiredOptions, GoInspiredStackManager, StackConfig, StackError, VmaSnapshot,
};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const HIGH_VMA_BASE_STACKS: usize = 400_000;
const HIGH_VMA_SAMPLE_STACKS: usize = 100_000;
const HIGH_VMA_SAMPLES: usize = 10;
const VMA_COMPONENT_SAMPLES: usize = 10;
const VMA_COMPONENT_OPERATIONS: usize = 1_000;

mod synchronization;
mod high_vma;
mod components;
mod support;
