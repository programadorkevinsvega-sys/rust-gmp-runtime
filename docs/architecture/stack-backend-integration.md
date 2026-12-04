# Stack backend integration boundary

## Decision

The runtime shares only an integration contract. It does not share allocator
implementations, memory-management policies, synchronization strategies, or
reclamation algorithms.

The current `StackBackend` selector and private `StackLease` are the boundary:
the selected manager allocates its native lease; the lease exposes only the
validated stack bounds needed to initialize a routine context and retains
ownership until it is dropped. Dispatch between the two backends happens at
allocation time, not on every context switch or scheduler operation.

## Backend ownership

- **Fixed Stack** remains responsible for its individual mappings, guard pages,
  VMA admission/preflight, accounting, and native release behavior.
- **Go-inspired** remains responsible for spans, slots, global pools, optional
  Processor-local caches, its accounting, and its native release behavior.
- A backend-specific lease is never converted into the other backend's
  allocation or returned through the other backend's policy.
- Dropping a lease delegates reclamation to that lease's own implementation.
  The runtime must not manually recycle, remap, or reinterpret backend memory.

## Runtime and scheduler boundary

Routine context setup consumes only the common address bounds. Runtime,
Scheduler, Machine, and Processor must not inspect allocator-specific structures
or make allocation/reclamation decisions. In particular, a Processor must not
become a generic memory manager and Fixed Stack must not acquire a synthetic
cache merely to match Go-inspired behavior.

Processor-local cache use is an optimization owned by the Go-inspired backend.
It may be integrated only through an adapter that preserves exclusive cache
ownership and the existing backend API/semantics. A routine migration must never
cause a lease to be returned to the wrong Processor cache. If the correct
originating cache cannot be used safely, the Go-inspired lease's existing
global-pool release path remains authoritative. No scheduler affinity or
migration restriction may be introduced solely to accommodate a cache.

## Compatibility and performance invariants

- Preserve the existing `Routine::new(&StackManager, ...)` API and Fixed
  default.
- Backend selection must not change routine lifecycle, context-switching,
  panic, completion, queue, or scheduler semantics.
- Do not add locks, heap allocations, cache lookups, or backend dispatch to
  context-switch/dispatch hot paths unless measurements prove the change is
  necessary and beneficial.
- Do not change either allocator's internal implementation to satisfy the
  integration contract.
- Keep each backend independently selectable and benchmarkable.

## Acceptance gates

1. Default and all-feature builds, tests, Clippy, formatting, and docs pass.
2. Shared conformance tests cover both backends for routine creation,
   execution, completion, panic, concurrent use, and ownership release.
3. Backend-specific tests continue to verify each allocator's own accounting,
   guard/mapping or span/slot invariants, cache behavior, and shutdown cleanup.
4. Run the existing allocator tournament and original backend benchmarks with
   identical stack sizes, worker counts, operation counts, warmups, repetitions,
   and machine conditions. Preserve raw samples and compare throughput and
   latency distributions; do not infer performance from compilation or from a
   scheduler-only benchmark.
5. Any regression in established high-throughput allocator workloads must be
   explained and resolved before acceptance. A shared API is not permission to
   trade away either backend's demonstrated throughput.
6. F3/F4 behavior and acceptance tests remain unchanged and green.
