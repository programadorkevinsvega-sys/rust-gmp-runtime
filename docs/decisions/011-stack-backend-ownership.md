# ADR 011: Native ownership of selectable stack backends

- **Status:** Accepted as a mandatory integration constraint
- **Date:** 2026-12-04
- **Scope:** Runtime-wide; all current and future phases

## Context

The repository contains two allocator implementations with materially different
memory layouts, allocation strategies, synchronization, reuse, accounting, and
release behavior. Fixed Stack uses individual mappings and guard pages with
VMA admission/preflight. Go-inspired uses spans, slots, pools, and backend-owned
local caches. Only Go-inspired participates in runtime routine execution; Fixed
is retained as a standalone allocator for native tests and allocator-only
benchmarks. No shared runtime selector may admit Fixed into Routine or Scheduler.

## Decision

Share only the minimum integration contract: request a stack from a selected
backend, obtain validated address bounds required for context initialization,
and retain a native lease whose own backend performs reclamation.

Ownership is explicit:

- **Routine** owns the lease during the routine lifecycle.
- **Fixed Stack** owns its mappings, guard pages, admission/preflight,
  accounting, and release policy.
- **Go-inspired** owns its spans, slots, pools, local caches, synchronization,
  accounting, and release policy.
- **Processor** owns execution coordination and queues, not stack memory.
- **Machine** owns worker execution, not stack memory.
- **Scheduler** owns admission and scheduling policy, not allocation,
  caching, recycling, accounting, or reclamation.

The common contract must not expose allocator internals or force either backend
to emulate the other's policy. Backend selection occurs at allocation time,
not on context-switch or scheduler-dispatch hot paths.

Local caches remain private to the backend that implements them. The runtime
adapter selects one cache per native thread and calls the backend's existing
allocate_cached()/release_to_cache() APIs. A migrated lease is returned to the
cache of the thread that releases it, without scheduler affinity or restrictions
on work stealing. If local cache access/release fails, the lease follows the
backend's native global-pool/Drop path. Thread exit flushes its local cache.

No locks, heap allocations, cache lookups, synchronization, or backend dispatch
may be added to hot paths without reproducible evidence of necessity and
benefit. F3/F4 contracts and performance must remain intact. A third backend
must be integrable without modifying Scheduler, Machine, Processor, or existing
backends.

## Production default

Go-inspired is the production stack backend. `Routine::new(&StackManager, ...)` lazily initializes and reuses a Go-inspired manager shared by clones of the supplied `StackManager`. Applications that already own a long-lived backend can use `Routine::new_production(&StackBackend, ...)`. Fixed Stack remains available only as a standalone `StackManager` allocator for its native tests and allocator-only benchmarks. `Routine::new_with_backend()` rejects it with `RoutineError::UnsupportedStackBackend` before allocation. Go-inspired is the only backend allowed to create runtime routines. Neither allocator implementation is deleted, rewritten, or routed through the other's allocator.

## Consequences

- Each backend remains independently selectable, testable, and benchmarkable.
- Shared conformance tests validate lifecycle and lease behavior without
  replacing backend-native invariant tests.
- Benchmark parity must use equivalent workloads, stack sizes, worker counts,
  operation counts, warmups, repetitions, and machine conditions, retaining raw
  samples and throughput/latency distributions.
- Any regression against established backend workloads blocks acceptance until
  explained and resolved.
- Future changes that violate these boundaries require a new explicit
  architecture decision and human approval; performance claims alone do not
  waive ownership or safety invariants.

## References

- [SPEC Part XXIII](../../SPEC.md)
- [Roadmap constraints](../../PHASES.md)
- [Mandatory agent rules](../../agente_rules.d/55-stack-backends.md)
- [Integration contract](../architecture/stack-backend-integration.md)
