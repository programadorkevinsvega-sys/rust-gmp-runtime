use std::error::Error;

const POST_WARMUP_GROWTH_LIMIT_KIB: u64 = 1024;

pub(super) fn growth(previous: Option<u64>, current: Option<u64>) -> Option<u64> {
    match (previous, current) {
        (Some(previous), Some(current)) => Some(current.saturating_sub(previous)),
        _ => None,
    }
}

pub(super) fn ensure_post_warmup_growth(
    cycle: usize,
    cycles: usize,
    rss: Option<u64>,
    pss: Option<u64>,
    virtual_memory: Option<u64>,
) -> Result<(), Box<dyn Error>> {
    if cycle == cycles
        && [rss, pss, virtual_memory]
            .into_iter()
            .flatten()
            .any(|value| value > POST_WARMUP_GROWTH_LIMIT_KIB)
    {
        return Err(format!(
            "post-warmup process memory growth exceeded {POST_WARMUP_GROWTH_LIMIT_KIB} KiB: rss={rss:?}, pss={pss:?}, virtual={virtual_memory:?}"
        )
        .into());
    }
    Ok(())
}
