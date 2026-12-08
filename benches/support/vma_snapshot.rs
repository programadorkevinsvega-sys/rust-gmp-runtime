//! Streaming per-VMA Linux memory inventory and address-space growth attribution.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

#[derive(Clone, Debug, Default)]
struct Mapping {
    range: String,
    permissions: String,
    offset: String,
    device: String,
    inode: String,
    pathname: String,
    size: u64,
    rss: u64,
    pss: u64,
    pss_anon: u64,
    pss_file: u64,
    pss_shmem: u64,
    anonymous: u64,
    private_clean: u64,
    private_dirty: u64,
    shared_clean: u64,
    shared_dirty: u64,
    swap: u64,
}
impl Mapping {
    fn category(&self, stack_ranges: &[(usize, usize)]) -> &'static str {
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
fn range_key(range: &str) -> (usize, usize) {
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
fn parse_smaps() -> Result<Vec<Mapping>, std::io::Error> {
    let file = File::open("/proc/self/smaps")?;
    let mut out = Vec::new();
    let mut current: Option<Mapping> = None;
    for line in BufReader::new(file).lines() {
        let line = line?;
        let mut fields = line.split_whitespace();
        let first = fields.next().unwrap_or_default();
        let header = first.split_once('-').is_some_and(|(a, b)| {
            u64::from_str_radix(a, 16).is_ok() && u64::from_str_radix(b, 16).is_ok()
        });
        if header {
            if let Some(m) = current.take() {
                out.push(m);
            }
            let rest: Vec<_> = fields.collect();
            current = Some(Mapping {
                range: first.into(),
                permissions: rest.first().unwrap_or(&"").to_string(),
                offset: rest.get(1).unwrap_or(&"").to_string(),
                device: rest.get(2).unwrap_or(&"").to_string(),
                inode: rest.get(3).unwrap_or(&"").to_string(),
                pathname: rest.get(4..).unwrap_or_default().join(" "),
                ..Mapping::default()
            });
            continue;
        }
        let Some(m) = current.as_mut() else { continue };
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let value = raw
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "Size" => m.size = value,
            "Rss" => m.rss = value,
            "Pss" => m.pss = value,
            "Pss_Anon" => m.pss_anon = value,
            "Pss_File" => m.pss_file = value,
            "Pss_Shmem" => m.pss_shmem = value,
            "Anonymous" => m.anonymous = value,
            "Private_Clean" => m.private_clean = value,
            "Private_Dirty" => m.private_dirty = value,
            "Shared_Clean" => m.shared_clean = value,
            "Shared_Dirty" => m.shared_dirty = value,
            "Swap" => m.swap = value,
            _ => {}
        }
    }
    if let Some(m) = current {
        out.push(m);
    }
    Ok(out)
}
/// Writes each VMA with exact range, permissions, backing identity and resident accounting.
pub fn write_snapshot(
    path: impl AsRef<Path>,
    phase: &str,
    stack_ranges: &[(usize, usize)],
) -> Result<usize, Box<dyn std::error::Error>> {
    let mappings = parse_smaps()?;
    let mut file = BufWriter::new(File::create(path)?);
    writeln!(
        file,
        "phase\tcategory\trange\tpermissions\toffset\tdevice\tinode\tpathname\tsize_kib\trss_kib\tpss_kib\tpss_anon_kib\tpss_file_kib\tpss_shmem_kib\tanonymous_kib\tprivate_clean_kib\tprivate_dirty_kib\tshared_clean_kib\tshared_dirty_kib\tswap_kib"
    )?;
    for m in &mappings {
        writeln!(
            file,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            phase,
            m.category(stack_ranges),
            m.range,
            m.permissions,
            m.offset,
            m.device,
            m.inode,
            m.pathname.replace('\t', " "),
            m.size,
            m.rss,
            m.pss,
            m.pss_anon,
            m.pss_file,
            m.pss_shmem,
            m.anonymous,
            m.private_clean,
            m.private_dirty,
            m.shared_clean,
            m.shared_dirty,
            m.swap
        )?;
    }
    file.flush()?;
    Ok(mappings.len())
}
#[derive(Default)]
struct Row {
    range: String,
    size: u64,
    rss: u64,
    pss: u64,
    category: String,
}
fn next_row(reader: &mut impl BufRead, line: &mut String) -> Result<Option<Row>, std::io::Error> {
    loop {
        line.clear();
        if reader.read_line(line)? == 0 {
            return Ok(None);
        };
        if line.starts_with("phase\t") {
            continue;
        }
        let f: Vec<_> = line.trim_end().split('\t').collect();
        if f.len() != 20 {
            continue;
        }
        let n = |i: usize| f[i].parse::<u64>().unwrap_or(0);
        return Ok(Some(Row {
            range: f[2].to_owned(),
            category: f[1].to_owned(),
            size: n(8),
            rss: n(9),
            pss: n(10),
        }));
    }
}
/// Streaming merge comparison: bounded memory even for millions of VMAs.
pub fn compare(
    before: impl AsRef<Path>,
    after: impl AsRef<Path>,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut a = BufReader::new(File::open(before)?);
    let mut b = BufReader::new(File::open(after)?);
    let mut la = String::new();
    let mut lb = String::new();
    let mut x = next_row(&mut a, &mut la)?;
    let mut y = next_row(&mut b, &mut lb)?;
    let (mut na, mut nb, mut added, mut removed, mut changed) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut size_delta, mut rss_delta, mut pss_delta) = (0i128, 0i128, 0i128);
    let (mut added_examples, mut removed_examples, mut changed_examples) =
        (Vec::new(), Vec::new(), Vec::new());
    let mut categories = BTreeMap::<String, (u64, u64, u64, u64)>::new();
    while x.is_some() || y.is_some() {
        match (&x, &y) {
            (Some(left), Some(right)) if left.range == right.range => {
                na += 1;
                nb += 1;
                size_delta += right.size as i128 - left.size as i128;
                rss_delta += right.rss as i128 - left.rss as i128;
                pss_delta += right.pss as i128 - left.pss as i128;
                if left.size != right.size || left.rss != right.rss || left.pss != right.pss {
                    changed += 1;
                    if changed_examples.len() < 32 {
                        changed_examples.push((
                            left.range.clone(),
                            right.size as i128 - left.size as i128,
                            right.rss as i128 - left.rss as i128,
                            right.pss as i128 - left.pss as i128,
                        ));
                    }
                }
                let e = categories.entry(right.category.clone()).or_default();
                e.0 += 1;
                e.1 += right.size;
                e.2 += right.rss;
                e.3 += right.pss;
                x = next_row(&mut a, &mut la)?;
                y = next_row(&mut b, &mut lb)?;
            }
            (Some(left), Some(right)) if range_key(&left.range) < range_key(&right.range) => {
                na += 1;
                removed += 1;
                if removed_examples.len() < 32 {
                    removed_examples.push(left.range.clone());
                }
                size_delta -= left.size as i128;
                rss_delta -= left.rss as i128;
                pss_delta -= left.pss as i128;
                x = next_row(&mut a, &mut la)?;
            }
            (Some(_), Some(right)) => {
                nb += 1;
                added += 1;
                if added_examples.len() < 32 {
                    added_examples.push(right.range.clone());
                }
                size_delta += right.size as i128;
                rss_delta += right.rss as i128;
                pss_delta += right.pss as i128;
                let e = categories.entry(right.category.clone()).or_default();
                e.0 += 1;
                e.1 += right.size;
                e.2 += right.rss;
                e.3 += right.pss;
                y = next_row(&mut b, &mut lb)?;
            }
            (Some(left), None) => {
                na += 1;
                removed += 1;
                size_delta -= left.size as i128;
                rss_delta -= left.rss as i128;
                pss_delta -= left.pss as i128;
                x = next_row(&mut a, &mut la)?;
            }
            (None, Some(right)) => {
                nb += 1;
                added += 1;
                size_delta += right.size as i128;
                rss_delta += right.rss as i128;
                pss_delta += right.pss as i128;
                let e = categories.entry(right.category.clone()).or_default();
                e.0 += 1;
                e.1 += right.size;
                e.2 += right.rss;
                e.3 += right.pss;
                y = next_row(&mut b, &mut lb)?;
            }
            (None, None) => break,
        }
    }
    Ok(format!(
        "vma_attribution before_count={na} after_count={nb} added_count={added} removed_count={removed} changed_count={changed} size_delta_kib={size_delta} rss_delta_kib={rss_delta} pss_delta_kib={pss_delta} added_range_examples={added_examples:?} removed_range_examples={removed_examples:?} resized_range_examples={changed_examples:?} after_categories={categories:?}"
    ))
}
