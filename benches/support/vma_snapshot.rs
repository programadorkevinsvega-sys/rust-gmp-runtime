//! Streaming per-VMA Linux memory inventory and address-space growth attribution.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

#[path = "vma_snapshot/model.rs"]
mod model;
#[path = "vma_snapshot/read.rs"]
mod read;

use model::{Mapping, range_key};
use read::{next_row, parse_smaps};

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
