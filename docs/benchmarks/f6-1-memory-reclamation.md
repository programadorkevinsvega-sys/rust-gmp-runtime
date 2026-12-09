# F6.1 stack memory reclamation

## Production backend and public contract

All measurements in this report target the Go-inspired production backend. Fixed Stack remains available only for explicit selection and comparative benchmarks.

The public Go-inspired manager exposes:

- `stack_size()`: page-aligned usable stack capacity in bytes. It excludes the guard page and span padding.
- `trim()`: releases fully idle spans while retaining the configured warm-span count.
- `trim_to_retained_spans(n)`: applies an explicit warm-span target.
- `release_empty_spans()`: releases every fully idle span, ignoring warm-span retention.
- `flush_all_caches_and_release_empty_spans(caches)` and `purge(caches)`: flush every caller-supplied manager-owned worker cache, then release all fully idle spans.

A purge is only complete when the caller has reached a scheduler safe point and supplies every live cache owned by the manager. Active leases, suspended routines, and spans referenced by caches are never unmapped. Worker-local caches must not be manipulated from another thread.

## Repeated lifecycle benchmark

`cargo bench --bench stackful_memory_cycles` runs three independent lifecycle cycles against one persistent Go-inspired manager. Each cycle:

1. Creates one million production stackful routines (configurable for local diagnostics).
2. Dispatches each routine into a real `Waiting` suspension.
3. Verifies the suspended cardinality and active stack lease count.
4. Wakes and resumes every routine to completion.
5. Waits for all worker-side stack leases to be returned.
6. Shuts down and joins the scheduler workers, allowing their TLS caches to flush.
7. Flushes the coordinator thread's cache, releases all empty spans, and requests `malloc_trim(0)` on Linux.
8. Records allocator counters and process RSS/PSS/anonymous/private/virtual memory after each phase.

The CI job runs all three cycles in one process with a 45-minute timeout and preserves the host description and raw measurements for 90 days.

The hard invariants are allocator-owned and deterministic: zero active stacks, zero reserved/accessible stack bytes, and zero free slots after purge. RSS is reported as a process-level observation, not used as a standalone leak assertion: allocator arenas, runtime metadata, shared pages, and kernel accounting can remain resident independently of stack mappings. The benchmark reports residual RSS bytes per routine and post-purge growth between cycles so the approximately 19 B/routine target can be evaluated against actual artifacts rather than asserted from a single noisy process snapshot.

## Suspended-stack page reclamation

No `MADV_DONTNEED` operation is applied to a suspended stack. Its contents are the live continuation: saved frames, return addresses, locals, and spill slots must remain byte-for-byte recoverable on resume and after migration.

A future opt-in page-reclamation policy may evaluate Linux `MADV_COLD` and/or `MADV_PAGEOUT`, which are advisory/preservation-oriented candidates rather than destructive discard. That work must be attached to a proven exclusive Waiting-state transition, cover the exact page-aligned usable range (never the guard page or context metadata), tolerate unsupported-kernel errors, and demonstrate unchanged continuation contents after same-worker and cross-worker resume. It must also measure resume page-fault latency and RSS/PSS effects. Until those conditions are met, no madvise-on-suspend behavior is enabled and no 1–2 KiB/routine claim is made.

## Acceptance evidence

- CI compiles and lints the benchmark before running it.
- All three cycles complete at one-million-routine cardinality on the same process and allocator manager.
- Every cycle reports suspended/resumed counts, stack metrics before and after purge, process memory snapshots, and residual RSS per routine.
- Allocator counters return to zero after every purge; a nonzero counter fails the benchmark.
- Raw artifacts are retained and tied to the tested commit.
- The 19 B/routine and 1–2 KiB/routine figures remain measured targets, not assumed guarantees.

## CI evidence: first three-cycle run

The initial three-cycle artifact for commit `3311a14bda64a0358949d46e85840a6c4d754eaa` completed successfully on Linux x86_64 (4 vCPUs, Intel Xeon Platinum 8573C, kernel 7.0.0-1020-azure). Each cycle suspended and resumed 1,000,000 routines and purged one span. Allocator counters after purge were zero in all three cycles.

Observed process memory after `malloc_trim(0)`:

| Measurement | Baseline | Cycle 1 | Cycle 2 | Cycle 3 |
| --- | ---: | ---: | ---: | ---: |
| RSS KiB | 2,204 | 18,612 | 18,652 | 18,652 |
| PSS KiB | 608 | 16,767 | 16,807 | 16,807 |
| Anonymous KiB | 132 | 16,088 | 16,128 | 16,128 |
| VmSize KiB | 3,600 | 1,471,936 | 1,571,036 | 1,571,036 |

The RSS delta relative to the initial process snapshot is 16,408 KiB, 16,448 KiB, and 16,448 KiB. At one million routines, the third-cycle residual is approximately 16.84 bytes/routine (the original integer output truncated this to 16). RSS and PSS grow by 40 KiB between cycles 1 and 2, then remain unchanged between cycles 2 and 3.

VmSize grows by 99,100 KiB between cycles 1 and 2, then remains unchanged between cycles 2 and 3. This is a one-time post-warmup increase, not evidence of a continuously growing leak; however, the approximately 1.5 GiB retained virtual address space is not explained by the original artifact. The original artifact contains only `smaps_rollup`/status rollups, not per-VMA attribution, so it cannot identify whether this is allocator heap/arena reservation or another anonymous mapping. The follow-up benchmark now records grouped `/proc/self/smaps` per-mapping totals after each purge, prints allocator counters at the suspended point, records whether `malloc_trim(0)` released pages, and fails if RSS/PSS/VmSize growth from cycle 2 to 3 exceeds 1 MiB.

The approximately 16.84 B/routine figure is a process RSS delta, not a per-routine allocator allocation measurement. It includes runtime, scheduler, allocator metadata, and other process overhead; it must not be presented as the exact retained cost of one routine. The deterministic no-live-stack evidence is the zeroed Go-inspired allocator counters and released span mappings.

## MADV_COLD / MADV_PAGEOUT decision

The initial implementation deliberately does not call either advice operation. The context transfer hook changes the lifecycle to `Waiting` before the assembly switch has completed. Therefore that hook is not a safe place to reclaim stack pages: the suspended stack is still executing until control has returned to the worker's scheduler stack.

A future opt-in policy is technically plausible only at a post-switch safe point, after the context-transfer guard is released. The reclamation path must then serialize with `wake()`/claim through the routine lifecycle lock (or an explicit reclaiming state), verify the routine is still `Waiting`, verify no context transfer is active, and operate only on the page-aligned usable stack range. It must never touch the guard page, scheduler stack, context metadata, or an active/runnable stack.

- `MADV_COLD` is the safer first experiment: it marks pages as cold and lets the kernel reclaim them under pressure; it does not guarantee an immediate RSS drop.
- `MADV_PAGEOUT` is more aggressive and may force reclaim/swap activity. It can preserve page contents, but may introduce major page faults and I/O latency on resume.
- `MADV_DONTNEED` remains prohibited for live suspended continuations because it discards their contents.

Recommendation: do not enable page reclamation by default yet. First add an opt-in `Cold` experiment and tests that suspend, advise, resume on the same worker, migrate/resume on another worker, verify stack-local sentinels and nested call frames, and race wake against reclamation. Measure RSS/PSS reduction, minor/major faults, swap, and p50/p95/p99 resume latency with and without advice. Only consider `PageOut` if `Cold` does not provide a useful memory reduction and the measured resume penalty is acceptable. The current three-cycle benchmark does not establish the safety or benefit of either advice mode.


## Component attribution contract (follow-up)

The updated memory-cycle benchmark emits the complete `GoInspiredStackMetrics` snapshot immediately before and after each purge, in addition to the process snapshots and grouped `/proc/self/smaps` totals. The one-million suspended-cardinality benchmark also emits grouped VMA totals after pressure trim.

The report separates measurements by ownership boundary; it does not relabel process-wide RSS as per-component memory:

| Component / layer | Measurement | Attribution quality |
| --- | --- | --- |
| Go-inspired stack spans | `reserved_virtual_bytes`, `accessible_virtual_bytes`, `spans_created/released`, active leases and free slots | Exact allocator-owned counters |
| Stack cache / pools | global and local free slots, cache hits/misses/refills/releases | Exact slot counts; byte size is derivable from the configured stride and slot count |
| Stack mapping syscalls | mmap/mprotect/munmap calls and elapsed time | Exact instrumented syscall totals |
| Process heap | `[heap]` VMA size/RSS/PSS/Anonymous/Private_Dirty | Exact VMA aggregate, but not split by Rust owner |
| Other anonymous mappings | VMA count and Size/RSS/PSS/Anonymous/Private_Dirty | Exact mapping-class aggregate, not runtime-component ownership |
| File-backed mappings | VMA count and Size/RSS/PSS/Private_Dirty | Exact mapping-class aggregate |
| Whole process | RSS/PSS/Anonymous/Private_Clean/Private_Dirty/Shared_Clean/Shared_Dirty/Swap/VmSize | Exact process snapshot, not a component attribution |

Routine/context objects, scheduler queues, completion handles, and allocator metadata share the process heap. The current production allocator does not tag live allocations with a stable owner component, so `smaps` cannot truthfully divide those resident bytes among them. Allocation-call instrumentation from the resume audit is cumulative requested allocation traffic by dispatch stage; it is not a live-byte or retained-RSS counter. Those values must not be presented as retained memory by component.

Accordingly, the current evidence provides exact stack-allocator ownership accounting and exact OS mapping-class accounting, while the sub-heap split among Routine/context, Scheduler/queues, completion state, and allocator metadata remains **not separately attributable**. Closing that last sub-heap split requires owner-tagged live-allocation accounting (including deallocation and realloc ownership transfer), with no shared mutable references across workers; until then it remains an explicit limitation rather than an inferred estimate.

The benchmark's `stack_allocator_component` record is emitted at each pre-/post-purge boundary. Its `before_purge` and `after_purge` fields are full allocator snapshots, so cache/pool/span/syscall counters can be reconciled with the process RSS/PSS/VMA deltas from the same cycle and exact commit.

## Integrated VMA audit: commit `f47c0ff6088a00f1690608837a0a8b104b889ea3`

The full three-cycle run completed in CI run [48409691831](https://github.com/programadorkevinsvega-sys/rust-gmp-runtime/actions/runs/48409691831). Its `stackful-memory-vma-audit` artifact contains raw per-VMA TSV inventories for every lifecycle phase in all three cycles, the host description, and the raw benchmark report. The TSV inventories were checked directly: the Waiting snapshots contain 2,000,055 / 2,000,054 / 2,000,054 VMAs in cycles 1 / 2 / 3. Each contains exactly 1,000,000 Go-inspired guard/inaccessible mappings and 1,000,000 usable-stack mappings; the remaining 55 / 54 / 54 VMAs are non-stack mappings.

Environment: Linux x86_64, AMD EPYC 7763, 4 vCPUs, 16 GiB RAM. The workflow raised `vm.max_map_count` from 262,144 to 4,194,304 for the measurement and restored the original value afterward. At one million suspended routines the observed VMA count was 2,000,055 (47.685% of the configured limit).

Each cycle created, suspended, resumed, and shut down one million real stackful routines using 16 KiB usable stacks and four workers. At the suspended point the allocator reported 1,000,000 active stacks, 20,480,000,000 reserved bytes and 16,384,000,000 accessible bytes. After shutdown, 64 free slots remained in one retained span; default trim retained it, and pressure trim released that one span. The VMA inventory then contained 47 mappings and no Go-inspired guard or usable-stack mappings.

Observed process memory after `malloc_trim(0)`:

| Measurement | Baseline | Cycle 1 | Cycle 2 | Cycle 3 |
| --- | ---: | ---: | ---: | ---: |
| RSS KiB | 2,164 | 19,640 | 19,648 | 19,664 |
| PSS KiB | 693 | 17,919 | 17,927 | 17,943 |
| Anonymous KiB | 136 | 17,100 | 17,108 | 17,124 |
| VmSize KiB | 3,684 | 1,783,516 | 1,915,136 | 1,915,144 |

The third-cycle RSS delta is 17,500 KiB, approximately 17.92 bytes per routine relative to the initial process snapshot. The PSS delta is 17,250 KiB, approximately 17.66 bytes per routine. These are process-level residuals, not exact retained bytes owned by each routine.

The new per-VMA attribution resolves the earlier unexplained virtual-memory increase. VmSize rises by 131,620 KiB from cycle 1 to cycle 2, then only 8 KiB from cycle 2 to cycle 3. `mallinfo2` reports the glibc arena increasing from 1,546,383,360 bytes to 1,681,162,240 bytes in the same transition, then remaining effectively stable at 1,681,170,432 bytes. After `malloc_trim(0)`, the remaining libc heap/allocator VMA is about 1,641,240 KiB in size but only 16,948 KiB resident/PSS. The one-time VmSize increase is therefore attributed to the process libc heap/arena mapping, not retained Go-inspired stack mappings; the cycle-2-to-3 gate passes with RSS +16 KiB, PSS +16 KiB and VmSize +8 KiB.

Before `malloc_trim(0)`, pressure-trimmed RSS remains approximately 1.51–1.64 GiB because most of that memory is still resident in the libc allocator heap. `malloc_trim(0)` reduces RSS to approximately 19.6 MiB and PSS to approximately 17.9 MiB. This call is a diagnostic benchmark phase, not a production shutdown policy. The remaining process heap reservation is reported separately from the Go-inspired stack allocator, whose stack VMAs are absent after pressure trim.

The evidence now supports these distinct conclusions:

- **Stack allocator reclamation:** complete; active leases and stack mappings reach zero after shutdown and pressure trim.
- **VMA pressure:** measured directly; one million suspended routines use about 2.0 million VMAs on this host.
- **Process RSS:** falls to about 19.6 MiB after explicit libc trim; this residual is process/runtime/allocator overhead, not live stacks.
- **Virtual heap reservation:** one-time growth occurs between the first and second cycle and is attributed to the libc allocator heap; it does not continue accumulating between cycles 2 and 3.
- **MADV policy:** unchanged; no advice operation is enabled on suspended stacks.

