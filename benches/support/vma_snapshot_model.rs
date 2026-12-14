#[derive(Clone, Debug, Default)]
pub(super) struct Mapping {
    pub(super) range: String,
    pub(super) permissions: String,
    pub(super) offset: String,
    pub(super) device: String,
    pub(super) inode: String,
    pub(super) pathname: String,
    pub(super) size: u64,
    pub(super) rss: u64,
    pub(super) pss: u64,
    pub(super) pss_anon: u64,
    pub(super) pss_file: u64,
    pub(super) pss_shmem: u64,
    pub(super) anonymous: u64,
    pub(super) private_clean: u64,
    pub(super) private_dirty: u64,
    pub(super) shared_clean: u64,
    pub(super) shared_dirty: u64,
    pub(super) swap: u64,
}

impl Mapping {
    pub(super) fn category(&self, stack_ranges: &[(usize, usize)]) -> &'static str {
        let (start, end) = range_key(&self.range);
        if stack_ranges.iter().any(|(a, b)| start < *b && *a < end) {
            if self.permissions.starts_with("---") {
                return "go_inspired_stack_guard_or_inaccessible_reservation";
            }
            return "go_inspired_stack_usable_or_retained_pages";
        }
        match self.pathname.as_str() {
            "[heap]" => "libc_heap_or_allocator_heap",
            name if name.starts_with("[stack") => "native_thread_stack",
            name if name.starts_with('[') => "kernel_special",
            name if name.starts_with('/') => "file_backed_library_or_file",
            _ => "anonymous_unclassified_stack_allocator_or_runtime",
        }
    }
}

pub(super) fn range_key(range: &str) -> (usize, usize) {
    let mut parts = range.split('-');
    let start = parts
        .next()
        .and_then(|value| usize::from_str_radix(value, 16).ok())
        .unwrap_or(0);
    let end = parts
        .next()
        .and_then(|value| usize::from_str_radix(value, 16).ok())
        .unwrap_or(0);
    (start, end)
}
