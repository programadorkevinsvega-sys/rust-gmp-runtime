//! Linux process memory breakdown from smaps_rollup, with status fallback.
#![expect(
    unsafe_code,
    reason = "the benchmark probes glibc malloc_trim after stack unmapping"
)]
use std::fs;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LibcAllocatorStats {
    pub arena_bytes: u64,
    pub allocated_bytes: u64,
    pub free_bytes: u64,
    pub mmapped_bytes: u64,
    pub mmapped_blocks: u64,
    pub releasable_top_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ProcessMemory {
    pub rss_kib: Option<u64>,
    pub pss_kib: Option<u64>,
    pub anonymous_kib: Option<u64>,
    pub pss_anon_kib: Option<u64>,
    pub pss_file_kib: Option<u64>,
    pub pss_shmem_kib: Option<u64>,
    pub private_clean_kib: Option<u64>,
    pub private_dirty_kib: Option<u64>,
    pub shared_clean_kib: Option<u64>,
    pub shared_dirty_kib: Option<u64>,
    pub swap_kib: Option<u64>,
    pub virtual_kib: Option<u64>,
    pub glibc_allocator: Option<LibcAllocatorStats>,
}

/// Returns the glibc allocator accounting fields for explicit benchmark reporting.
pub(super) fn allocator_stats(
    memory: ProcessMemory,
) -> Option<(u64, u64, u64, u64, u64, u64)> {
    memory.glibc_allocator.map(|stats| {
        (
            stats.arena_bytes,
            stats.allocated_bytes,
            stats.free_bytes,
            stats.mmapped_bytes,
            stats.mmapped_blocks,
            stats.releasable_top_bytes,
        )
    })
}

pub(super) fn snapshot() -> ProcessMemory {
    let glibc_allocator = libc_allocator_stats();
    if let Ok(contents) = fs::read_to_string("/proc/self/smaps_rollup") {
        let mut memory = ProcessMemory {
            glibc_allocator,
            ..ProcessMemory::default()
        };
        for line in contents.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let parsed = value
                .split_whitespace()
                .next()
                .and_then(|part| part.parse::<u64>().ok());
            match key {
                "Rss" => memory.rss_kib = parsed,
                "Pss" => memory.pss_kib = parsed,
                "Anonymous" => memory.anonymous_kib = parsed,
                "Pss_Anon" => memory.pss_anon_kib = parsed,
                "Pss_File" => memory.pss_file_kib = parsed,
                "Pss_Shmem" => memory.pss_shmem_kib = parsed,
                "Private_Clean" => memory.private_clean_kib = parsed,
                "Private_Dirty" => memory.private_dirty_kib = parsed,
                "Shared_Clean" => memory.shared_clean_kib = parsed,
                "Shared_Dirty" => memory.shared_dirty_kib = parsed,
                "Swap" => memory.swap_kib = parsed,
                _ => {}
            }
        }
        if memory.rss_kib.is_some() {
            memory.virtual_kib = fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|status| {
                    status.lines().find_map(|line| {
                        line.strip_prefix("VmSize:")
                            .and_then(|value| value.split_whitespace().next())
                            .and_then(|value| value.parse().ok())
                    })
                });
            return memory;
        }
    }
    let mut memory = ProcessMemory {
        glibc_allocator,
        ..ProcessMemory::default()
    };
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(value) = line.strip_prefix("VmRSS:") {
                memory.rss_kib = value.split_whitespace().next().and_then(|v| v.parse().ok());
            } else if let Some(value) = line.strip_prefix("VmSize:") {
                memory.virtual_kib = value.split_whitespace().next().and_then(|v| v.parse().ok());
            }
        }
    }
    memory
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[repr(C)]
        let mut memory = ProcessMemory {
            glibc_allocator,
            ..ProcessMemory::default()
        };
#[derive(Clone, Copy, Default)]
struct MallInfo2 {
    arena: usize,
    ordblks: usize,
    smblks: usize,
    hblks: usize,
    hblkhd: usize,
    usmblks: usize,
    fsmblks: usize,
    uordblks: usize,
    fordblks: usize,
    keepcost: usize,
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
unsafe extern "C" {
    fn mallinfo2() -> MallInfo2;
}

/// Returns glibc allocator arena and mmap accounting without allocating.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn libc_allocator_stats() -> Option<LibcAllocatorStats> {
    // SAFETY: mallinfo2 takes no pointers and returns the documented glibc value struct.
    let stats = unsafe { mallinfo2() };
    Some(LibcAllocatorStats {
        arena_bytes: stats.arena as u64,
        allocated_bytes: stats.uordblks as u64,
        free_bytes: stats.fordblks as u64,
        mmapped_bytes: stats.hblkhd as u64,
        mmapped_blocks: stats.hblks as u64,
        releasable_top_bytes: stats.keepcost as u64,
    })
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn libc_allocator_stats() -> Option<LibcAllocatorStats> {
    None
}

/// Returns fully free glibc heap pages to the kernel on Linux.
#[cfg(target_os = "linux")]
pub(super) fn trim_libc_heap() -> bool {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    let mut memory = ProcessMemory {
        glibc_allocator,
        ..ProcessMemory::default()
    };
    // SAFETY: malloc_trim has no pointer arguments and is safe to call with zero padding.
    unsafe { malloc_trim(0) != 0 }
}
#[cfg(not(target_os = "linux"))]
pub(super) fn trim_libc_heap() -> bool {
    false
}
