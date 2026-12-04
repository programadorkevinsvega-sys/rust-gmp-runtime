# Stack VMA pressure and mapping experiments

## Ownership boundary

All virtual-address-space accounting, admission, span sizing, retention, cache sizing,
and memory-pressure responses belong to the stack memory/allocator subsystem.
Scheduler, Processor, and Machine must not maintain parallel caches or independent
resource policies. The scheduler may expose lifecycle safe points needed by a future
mapping protocol, but the allocator owns the resulting memory transitions.

The runtime must never change the host's `vm.max_map_count`. CI may raise that
kernel setting on its disposable runner for an explicitly documented scale test.

## Current mapping model

Go-inspired reserves each span as one anonymous `PROT_NONE` mapping. Activating a
slot changes its usable region to `PROT_READ | PROT_WRITE` with `mprotect`; its
guard page remains inaccessible. The slot stays enabled when returned to a pool.
Consequently, a span containing many enabled slots can be split into many VMAs.
The configured estimate of two VMAs per stack is a preventive budget, not a
measurement of the kernel's actual VMA topology.

Changing slots-per-span or retained-span count does not by itself merge adjacent
regions with different protection flags. Releasing wholly idle spans does return
their mappings to the kernel, but it does not reduce VMA fragmentation while
those spans remain in use.

## Measurement first

Run:

```sh
RUST_GMP_VMA_SCALE_POINTS=1000,10000,100000 \
  cargo bench --bench vma_fragmentation --features allocator-benchmark
```

The benchmark performs three independent samples for each cardinality and
16/64/256 slots per span. It records process VMA count before and after allocation,
the configured kernel ceiling, allocation time, and the effect of releasing empty
spans. Compare the observed VMA delta with the two-per-stack estimate; do not
interpret the estimate as an exact kernel guarantee. Run the matrix on the same
kernel, commit, and runner class when comparing alternatives.

## Candidate: active-stack guard protection

A future prototype may keep inactive stack slots in uniform permissions and
enable their guard protection only while a stack is actively executing. This
could make VMA growth track simultaneously active stacks rather than all stacks
ever allocated. It is not safe to implement as a change to `GoInspiredStack::drop`
or `release_to_cache`: those operations represent lease/pool lifecycle, not
necessarily a context switch.

Before production integration, the runtime needs an explicit stack activation
protocol tied to actual machine-stack transitions:

1. Protect the guard before transferring execution onto a stack.
2. Keep every concurrently executing stack protected, including stacks on other
   workers.
3. Restore inactive mappings only after execution has safely left that stack.
4. Make migration and work stealing preserve the same invariant.
5. Treat every protection failure as a failed transition; never continue on a
   stack whose guard state is unknown.
6. Prove that no worker can access a slot while another worker changes its
   protection state.
7. Preserve guard-page fault tests and add concurrent transition, migration,
   and failure-injection tests.

The prototype must be isolated behind an experimental mapping strategy until
VMA count, RSS, activation/deactivation latency, allocator throughput, and
stack-overflow behavior have all been measured against the existing strategy.
No guard-page protection may be silently removed to improve benchmark results.

## Adaptive resource policy

After the mapping measurements, allocator-owned resource discovery can tune
span and cache targets from the actual environment (CPU parallelism, cgroup and
process memory limits, page size, and VMA headroom). These are sizing hints, not
hard routine-count caps. Resource pressure should trigger allocator-local cache
purging and idle-span reclamation. The policy must retain a safe admission margin,
refresh observations based on measured pressure, and propagate real OS resource
failures. It must not attempt to elevate global kernel limits or require root.
