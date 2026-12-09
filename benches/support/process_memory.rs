//! Linux process memory breakdown from smaps_rollup, with status fallback.
#![expect(
    unsafe_code,
    reason = "the benchmark probes glibc malloc_trim after stack unmapping"
)]
use std::fs;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ProcessMemory {
    pub rss_kib: Option<u64>,
    pub pss_kib: Option<u64>,
    pub anonymous_kib: Option<u64>,
    pub private_clean_kib: Option<u64>,
    pub private_dirty_kib: Option<u64>,
    pub shared_clean_kib: Option<u64>,
    pub shared_dirty_kib: Option<u64>,
    pub swap_kib: Option<u64>,
    pub virtual_kib: Option<u64>,
}

pub(super) fn snapshot() -> ProcessMemory {
    if let Ok(contents) = fs::read_to_string("/proc/self/smaps_rollup") {
        let mut memory = ProcessMemory::default();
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
    let mut memory = ProcessMemory::default();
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

/// Returns fully free glibc heap pages to the kernel on Linux.
#[cfg(target_os = "linux")]
pub(super) fn trim_libc_heap() -> bool {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    // SAFETY: malloc_trim has no pointer arguments and is safe to call with zero padding.
    unsafe { malloc_trim(0) != 0 }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn trim_libc_heap() -> bool {
    false
}

/// Summarizes per-VMA virtual size and resident accounting from `/proc/self/smaps`.
///
/// The rollup snapshot cannot attribute retained virtual address space to the
/// heap, anonymous mappings, or file-backed mappings. Keep this compact
/// breakdown in the CI artifact so post-purge reservations can be investigated.
#[allow(dead_code, reason = "used by the memory-cycle benchmark, not the cardinality benchmark")]
pub(super) fn mapping_summary() -> String {
    use std::collections::BTreeMap;

    #[derive(Default, Debug)]
    struct Totals {
        mappings: u64,
        size_kib: u64,
        rss_kib: u64,
        pss_kib: u64,
        anonymous_kib: u64,
        private_dirty_kib: u64,
        swap_kib: u64,
    }

    let Ok(contents) = fs::read_to_string("/proc/self/smaps") else {
        return "unavailable".to_owned();
    };
    let mut groups = BTreeMap::<String, Totals>::new();
    let mut current: Option<(String, Totals)> = None;

    fn finish(current: Option<(String, Totals)>, groups: &mut BTreeMap<String, Totals>) {
        if let Some((name, totals)) = current {
            let group = groups.entry(name).or_default();
            group.mappings += totals.mappings;
            group.size_kib += totals.size_kib;
            group.rss_kib += totals.rss_kib;
            group.pss_kib += totals.pss_kib;
            group.anonymous_kib += totals.anonymous_kib;
            group.private_dirty_kib += totals.private_dirty_kib;
            group.swap_kib += totals.swap_kib;
        }
    }

    for line in contents.lines() {
        let mut fields = line.split_whitespace();
        let first = fields.next().unwrap_or_default();
        let is_header = first.split_once('-').is_some_and(|(start, end)| {
            u64::from_str_radix(start, 16).is_ok() && u64::from_str_radix(end, 16).is_ok()
        });
        if is_header {
            finish(current.take(), &mut groups);
            let remaining = fields.collect::<Vec<_>>();
            let label = remaining.get(4..).unwrap_or_default().join(" ");
            let group =
                if label == "[heap]" || label.starts_with("[stack") || label.starts_with('[') {
                    label
                } else if label.starts_with('/') {
                    "file-backed".to_owned()
                } else {
                    "anonymous".to_owned()
                };
            current = Some((
                group,
                Totals {
                    mappings: 1,
                    ..Totals::default()
                },
            ));
            continue;
        }

        let Some((_, totals)) = current.as_mut() else {
            continue;
        };
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let Some(value) = value
            .split_whitespace()
            .next()
            .and_then(|part| part.parse::<u64>().ok())
        else {
            continue;
        };
        match key {
            "Size" => totals.size_kib = value,
            "Rss" => totals.rss_kib = value,
            "Pss" => totals.pss_kib = value,
            "Anonymous" => totals.anonymous_kib = value,
            "Private_Dirty" => totals.private_dirty_kib = value,
            "Swap" => totals.swap_kib = value,
            _ => {}
        }
    }
    finish(current, &mut groups);
    format!("{groups:?}")
}
