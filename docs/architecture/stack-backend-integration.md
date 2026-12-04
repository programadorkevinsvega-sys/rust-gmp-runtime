# Stack backend integration boundary

## Normative decision

The runtime shares only a minimal integration contract. It does not share
allocator implementations, memory-management policies, synchronization
strategies, caches, or reclamation algorithms. This is a cross-phase invariant,
not a temporary implementation preference.

## Responsibility and ownership

- **Fixed Stack backend:** owns individual mappings, guard pages, VMA
  admission/preflight, accounting, and native release behavior.
- **Go-inspired backend:** owns spans, slots, pools, backend-local caches,
  accounting, synchronization, and native release behavior.
- **Lease:** retains the selected backend's native ownership until its own
  destructor/release path runs. It must never be converted or released through
  another backend.
- **Routine:** owns the lease for its lifecycle; context initialization reads
  only validated stack bounds.
- **Processor:** owns execution coordination and queues, not stack allocation,
  caching, recycling, accounting, or release.
- **Machine:** owns worker execution, not stack memory management.
- **Scheduler:** admits, plans, selects, and distributes work; it never
  allocates, caches, accounts for, or releases stacks.

## Production backend selection

Go-inspired is the production default. Runtime composition creates one `StackBackend::production(StackConfig)` instance and shares that backend with all routine creation through `Routine::new_production()`. The backend must be long-lived for the runtime lifetime so its manager, global pool, accounting, and thread-local caches are reused across routines. Creating a fresh backend for each routine is not the production configuration.

Fixed Stack remains fully implemented and selectable through `StackBackend::fixed(StackManager)` and `Routine::new_with_backend()`. The legacy `Routine::new(&StackManager, ...)` constructor remains as a compatibility path for existing callers and explicitly selects Fixed; it is not the new production default. No allocator implementation is removed or rewritten.

## Minimal shared contract

The common boundary is limited to requesting a stack from a selected backend,
reading validated address bounds required by context initialization, retaining
the native lease, and dropping that lease through its originating backend.
Backend selection occurs at allocation/construction time, not in context
switching or scheduler dispatch. Go-inspired is selected by the production
factory; Fixed remains explicitly selectable.

No scheduler, machine, or processor code may inspect spans, slots, pools,
cache internals, guard pages, mappings, or allocator policy. No generic
allocator may absorb the existing backend policies.

## Cache ownership and migration

Local caches belong exclusively to the backend that implements them. The
runtime adapter lazily creates one existing `ProcessorStackCache` per native
thread in backend-private thread-local storage. Allocation calls the existing
`allocate_cached()`; lease destruction calls the existing
`release_to_cache()`. No allocator policy or cache algorithm is duplicated.

A lease may migrate freely. It is returned to the cache of the thread that
releases it, not pinned to the thread that allocated it. This makes work
stealing and cross-worker completion safe without a scheduler affinity rule.
If thread-local cache access is unavailable or release fails, the still-live
lease falls back to the Go-inspired manager's native global-pool Drop path.
Each thread flushes its cache through the existing cache Drop implementation
when that thread exits. Long-lived application threads can explicitly call
`StackBackend::flush_current_thread_cache()` to flush and remove their cache;
this operation is backend-owned and does not require Scheduler or Processor
participation.

## Hot-path and compatibility invariants

Do not add locks, heap allocations, cache lookups, synchronization, or backend
dispatch to context-switch/dispatch hot paths without reproducible evidence
that the change is necessary and beneficial. Preserve public APIs, routine
ownership/lifecycle, and F3/F4 guarantees. Neither allocator may be internally
rewritten to fit the common interface. A third backend must integrate through
the minimal contract without changes to Scheduler, Machine, Processor, or the
existing backends.

## Acceptance gates

1. Default and all-feature builds, tests, Clippy, formatting, and docs pass.
2. Shared conformance tests cover creation, valid bounds, execution,
   completion, panic, concurrent use, lease migration, and lease release for
   both backends. Go-inspired runtime tests must prove nonzero cache hits and
   the use of both cached allocation and cached release paths.
3. Backend-native tests continue to cover mapping/guard-page or span/slot/cache
   invariants, accounting, synchronization, and shutdown cleanup.
4. Run original backend benchmarks and the runtime integration benchmark with
   identical workloads, stack sizes, worker counts, operation counts, warmups,
   repetitions, and machine conditions. Preserve raw samples and report
   throughput, latency distributions, cache hits/misses/refills, and
   allocation counts.
5. Resolve and explain any regression against either backend's established
   workloads before acceptance.
6. F3/F4 behavior and acceptance tests remain unchanged and green.
