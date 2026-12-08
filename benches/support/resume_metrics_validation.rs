use std::error::Error;

pub(super) fn ensure_zero_nonterminal_allocations(
    sample: usize,
    total_resumes: usize,
    routines: usize,
    allocation_calls: usize,
    allocation_bytes: usize,
    reallocations: usize,
) -> Result<(), Box<dyn Error>> {
    if allocation_calls != 0 || allocation_bytes != 0 || reallocations != 0 {
        return Err(format!(
            "P0 allocation invariant failed after warm-up: sample={sample} nonterminal_resumes={} nonterminal_allocation_calls={allocation_calls} nonterminal_allocated_bytes={allocation_bytes} nonterminal_reallocations={reallocations}; required zero allocation calls, zero allocated bytes, and zero reallocations on every nonterminal resume",
            total_resumes - routines,
        )
        .into());
    }
    Ok(())
}
