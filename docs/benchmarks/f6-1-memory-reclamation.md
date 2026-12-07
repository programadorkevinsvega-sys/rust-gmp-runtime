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

The hard invariants are allocator-owned and deterministic: zero active stacks, zero reserved/accessibile stack bytes, and zero free slots after purge. RSS is reported as a process-level observation, not used as a standalone leak assertion: allocator arenas, runtime metadata, shared pages, and kernel accounting can remain resident independently of stack mappings. The benchmark reports residual RSS bytes per routine and post-purge growth between cycles so the approximately 19 B/routine target can be evaluated against actual artifacts rather than asserted from a single noisy process snapshot.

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
