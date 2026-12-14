use std::error::Error;
use std::time::Instant;

use rust_gmp_runtime::stack::GoInspiredStackManager;

use super::{process_memory, vma_snapshot};
use super::memory_cycle_validation;

pub(super) fn finish_cycle(
    cycle: usize,
    cycles: usize,
    count: usize,
    started: Instant,
    manager: &GoInspiredStackManager,
    previous_post_purge: &mut Option<process_memory::ProcessMemory>,
    previous_vma_path: &mut Option<String>,
    prefix: &str,
    waiting_vmas: &str,
    suspended_mem: process_memory::ProcessMemory,
    waiting: usize,
    resumed: usize,
    creation_ns: u128,
    suspension_ns: u128,
    resume_ns: u128,
    shutdown_ns: u128,
    suspended_active_stacks: u64,
    suspended_reserved_virtual_bytes: u64,
    suspended_accessible_virtual_bytes: u64,
) -> Result<(), Box<dyn Error>> {
        let before_purge = manager.metrics()?;
        let mem_before = process_memory::snapshot();
        let glibc_before = process_memory::allocator_stats(mem_before);
        let before_path = format!("{prefix}-before-purge-vmas.tsv");
        let before_ranges = manager.reserved_span_ranges()?;
        let before_vmas = vma_snapshot::write_snapshot(&before_path, "before_purge", &before_ranges)?;
    
        let default_trim_started = Instant::now();
        let default_trimmed_spans = manager.trim()?;
        let default_trim_ns = default_trim_started.elapsed().as_nanos();
        let after_default_trim = manager.metrics()?;
        let mem_after_default_trim = process_memory::snapshot();
        let glibc_after_default_trim = process_memory::allocator_stats(mem_after_default_trim);
        let default_path = format!("{prefix}-after-default-trim-vmas.tsv");
        let default_ranges = manager.reserved_span_ranges()?;
        let default_vmas =
            vma_snapshot::write_snapshot(&default_path, "after_default_trim", &default_ranges)?;
        let default_delta = vma_snapshot::compare(&before_path, &default_path)?;
    
        let pressure_trim_started = Instant::now();
        let pressure_trimmed_spans = manager.trim_to_retained_spans(0)?;
        let pressure_trim_ns = pressure_trim_started.elapsed().as_nanos();
        let after_pressure_trim = manager.metrics()?;
        let mem_after_pressure_trim = process_memory::snapshot();
        let glibc_after_pressure_trim = process_memory::allocator_stats(mem_after_pressure_trim);
        let pressure_path = format!("{prefix}-after-pressure-trim-vmas.tsv");
        let pressure_ranges = manager.reserved_span_ranges()?;
        if !pressure_ranges.is_empty() {
            return Err(format!(
                "cycle {cycle}: stack spans remain after pressure trim: {}",
                pressure_ranges.len()
            )
            .into());
        }
        let pressure_vmas =
            vma_snapshot::write_snapshot(&pressure_path, "after_pressure_trim", &pressure_ranges)?;
        let pressure_delta = vma_snapshot::compare(&default_path, &pressure_path)?;
    
        let libc_trim = process_memory::trim_libc_heap();
        let mem_after_libc = process_memory::snapshot();
        let glibc_after_libc_trim = process_memory::allocator_stats(mem_after_libc);
        let libc_path = format!("{prefix}-after-libc-trim-vmas.tsv");
        let libc_ranges = manager.reserved_span_ranges()?;
        let libc_vmas = vma_snapshot::write_snapshot(&libc_path, "after_libc_trim", &libc_ranges)?;
        let libc_delta = vma_snapshot::compare(&pressure_path, &libc_path)?;
        let cycle_vma_delta = if let Some(previous) = previous_vma_path.as_ref() {
            vma_snapshot::compare(previous, &libc_path)?
        } else {
            "vma_cycle_comparison=baseline_unavailable".to_owned()
        };
        let rss_growth = memory_cycle_validation::growth(
            previous_post_purge
                .as_ref()
                .and_then(|memory| memory.rss_kib),
            mem_after_libc.rss_kib,
        );
        let pss_growth = memory_cycle_validation::growth(
            previous_post_purge
                .as_ref()
                .and_then(|memory| memory.pss_kib),
            mem_after_libc.pss_kib,
        );
        let vmsize_growth = memory_cycle_validation::growth(
            previous_post_purge
                .as_ref()
                .and_then(|memory| memory.virtual_kib),
            mem_after_libc.virtual_kib,
        );
        memory_cycle_validation::ensure_post_warmup_growth(
            cycle,
            cycles,
            rss_growth,
            pss_growth,
            vmsize_growth,
        )?;
        *previous_post_purge = Some(mem_after_libc);
        *previous_vma_path = Some(libc_path.clone());
        println!(
            "memory_cycle cycle={cycle} created={count} creation_ns={creation_ns} suspension_ns={suspension_ns} suspended={waiting} resumed={resumed} resume_ns={resume_ns} shutdown_ns={shutdown_ns} stacks_active_waiting={} stack_reserved_waiting={} stack_accessible_waiting={} memory_waiting={suspended_mem:?} vmas_waiting={waiting_vmas} memory_before_purge={mem_before:?} glibc_before={glibc_before:?} vmas_before_purge={before_vmas} active_before_purge={} reserved_before_purge={} free_slots_before_purge={} default_trimmed_spans={default_trimmed_spans} default_trim_ns={default_trim_ns} memory_after_default_trim={mem_after_default_trim:?} glibc_after_default_trim={glibc_after_default_trim:?} vmas_after_default_trim={default_vmas} active_after_default_trim={} reserved_after_default_trim={} free_slots_after_default_trim={} pressure_trimmed_spans={pressure_trimmed_spans} pressure_trim_ns={pressure_trim_ns} memory_after_pressure_trim={mem_after_pressure_trim:?} glibc_after_pressure_trim={glibc_after_pressure_trim:?} vmas_after_pressure_trim={pressure_vmas} memory_after_libc_trim={mem_after_libc:?} glibc_after_libc_trim={glibc_after_libc_trim:?} vmas_after_libc_trim={libc_vmas} malloc_trim_released={libc_trim} {default_delta} {pressure_delta} {libc_delta} {cycle_vma_delta} rss_growth_vs_previous_cycle_kib={rss_growth:?} pss_growth_vs_previous_cycle_kib={pss_growth:?} vmsize_growth_vs_previous_cycle_kib={vmsize_growth:?} elapsed_ns={}",
            suspended_active_stacks,
            suspended_reserved_virtual_bytes,
            suspended_accessible_virtual_bytes,
            before_purge.active_stacks,
            before_purge.reserved_virtual_bytes,
            before_purge.global_free_slots + before_purge.local_free_slots,
            after_default_trim.active_stacks,
            after_default_trim.reserved_virtual_bytes,
            after_default_trim.global_free_slots + after_default_trim.local_free_slots,
            started.elapsed().as_nanos()
        );
        if resumed != count
            || after_pressure_trim.active_stacks != 0
            || after_pressure_trim.reserved_virtual_bytes != 0
            || after_pressure_trim.accessible_virtual_bytes != 0
            || after_pressure_trim.global_free_slots != 0
            || after_pressure_trim.local_free_slots != 0
        {
            return Err(format!(
                "cycle {cycle}: stack allocator not fully purged: {after_pressure_trim:?}"
            )
            .into());
        }
    Ok(())
}
