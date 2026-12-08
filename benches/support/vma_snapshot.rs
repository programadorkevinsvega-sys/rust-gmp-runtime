//! Per-VMA Linux memory inventory and address-space growth attribution.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Mapping {
    range: String,
    permissions: String,
    offset: String,
    device: String,
    inode: String,
    pathname: String,
    size_kib: u64,
    rss_kib: u64,
    pss_kib: u64,
    anonymous_kib: u64,
    private_clean_kib: u64,
    private_dirty_kib: u64,
    shared_clean_kib: u64,
    shared_dirty_kib: u64,
    swap_kib: u64,
}

impl Mapping {
    fn key(&self) -> String { self.range.clone() }

    fn category(&self) -> &'static str {
        let name = self.pathname.as_str();
        if name == "[heap]" { "libc_heap_or_allocator" }
        else if name.starts_with("[stack") { "native_thread_stack" }
        else if name.starts_with('[') { "kernel_special_mapping" }
        else if name.starts_with('/') { "file_backed_library_or_file" }
        else { "anonymous_mapping_stack_or_runtime_metadata" }
    }
}

fn parse() -> Result<Vec<Mapping>, std::io::Error> {
    let text = fs::read_to_string("/proc/self/smaps")?;
    let mut mappings = Vec::new();
    let mut current: Option<Mapping> = None;
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let first = fields.next().unwrap_or_default();
        let is_header = first.split_once('-').is_some_and(|(a,b)|
            u64::from_str_radix(a,16).is_ok() && u64::from_str_radix(b,16).is_ok());
        if is_header {
            if let Some(mapping) = current.take() { mappings.push(mapping); }
            let rest: Vec<_> = fields.collect();
            current = Some(Mapping {
                range: first.to_owned(),
                permissions: rest.first().unwrap_or(&"").to_string(),
                offset: rest.get(1).unwrap_or(&"").to_string(),
                device: rest.get(2).unwrap_or(&"").to_string(),
                inode: rest.get(3).unwrap_or(&"").to_string(),
                pathname: rest.get(4..).unwrap_or_default().join(" "),
                ..Mapping::default()
            });
            continue;
        }
        let Some(mapping) = current.as_mut() else { continue };
        let Some((key, raw)) = line.split_once(':') else { continue };
        let value = raw.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        match key {
            "Size" => mapping.size_kib=value, "Rss" => mapping.rss_kib=value,
            "Pss" => mapping.pss_kib=value, "Anonymous" => mapping.anonymous_kib=value,
            "Private_Clean" => mapping.private_clean_kib=value,
            "Private_Dirty" => mapping.private_dirty_kib=value,
            "Shared_Clean" => mapping.shared_clean_kib=value,
            "Shared_Dirty" => mapping.shared_dirty_kib=value, "Swap" => mapping.swap_kib=value,
            _ => {}
        }
    }
    if let Some(mapping)=current { mappings.push(mapping); }
    Ok(mappings)
}

/// Write the complete mapping inventory and return the number of VMAs.
pub fn write_snapshot(path: impl AsRef<Path>, phase: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let mappings=parse()?;
    let mut out=BufWriter::new(File::create(path)?);
    writeln!(out,"phase\tcategory\trange\tpermissions\toffset\tdevice\tinode\tpathname\tsize_kib\trss_kib\tpss_kib\tanonymous_kib\tprivate_clean_kib\tprivate_dirty_kib\tshared_clean_kib\tshared_dirty_kib\tswap_kib")?;
    for m in &mappings {
        writeln!(out,"{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            phase,m.category(),m.range,m.permissions,m.offset,m.device,m.inode,
            m.pathname.replace('\t'," "),m.size_kib,m.rss_kib,m.pss_kib,m.anonymous_kib,
            m.private_clean_kib,m.private_dirty_kib,m.shared_clean_kib,m.shared_dirty_kib,m.swap_kib)?;
    }
    out.flush()?;
    Ok(mappings.len())
}

/// Attribute VMA additions/removals/resizes between two snapshots by address.
pub fn compare(before: impl AsRef<Path>, after: impl AsRef<Path>) -> Result<String, Box<dyn std::error::Error>> {
    let a=parse_tsv(before)?; let b=parse_tsv(after)?;
    let ak:BTreeSet<_>=a.keys().cloned().collect();
    let bk:BTreeSet<_>=b.keys().cloned().collect();
    let added:Vec<_>=bk.difference(&ak).cloned().collect();
    let removed:Vec<_>=ak.difference(&bk).cloned().collect();
    let mut changed=Vec::new();
    for key in ak.intersection(&bk) {
        let x=&a[key]; let y=&b[key];
        if x.size_kib!=y.size_kib || x.rss_kib!=y.rss_kib || x.pss_kib!=y.pss_kib {
            changed.push((key.clone(),y.size_kib as i128-x.size_kib as i128,
                y.rss_kib as i128-x.rss_kib as i128,y.pss_kib as i128-x.pss_kib as i128));
        }
    }
    let sum=|map:&BTreeMap<String,Mapping>,keys:&BTreeSet<String>,f:fn(&Mapping)->u64| -> u64 {
        keys.iter().map(|k| f(&map[k])).sum()
    };
    Ok(format!("vma_delta before_count={} after_count={} added_count={} removed_count={} changed_count={} added_size_kib={} removed_size_kib={} net_size_kib={} added={:?} removed={:?} changed={:?}",
        a.len(),b.len(),added.len(),removed.len(),changed.len(),
        sum(&b,&bk.difference(&ak).cloned().collect(),|m|m.size_kib),
        sum(&a,&ak.difference(&bk).cloned().collect(),|m|m.size_kib),
        b.values().map(|m|m.size_kib as i128).sum::<i128>()-a.values().map(|m|m.size_kib as i128).sum::<i128>(),
        added,removed,changed))
}

// TSV parser deliberately consumes our own stable report format, avoiding lossy /proc resampling.
fn parse_tsv(path: impl AsRef<Path>) -> Result<BTreeMap<String,Mapping>, Box<dyn std::error::Error>> {
    let content=fs::read_to_string(path)?;
    let mut out=BTreeMap::new();
    for line in content.lines().skip(1) {
        let f:Vec<_>=line.split('\t').collect(); if f.len()<17 { continue; }
        let n=|i:usize| f[i].parse::<u64>().unwrap_or(0);
        let m=Mapping { range:f[2].into(),permissions:f[3].into(),offset:f[4].into(),
            device:f[5].into(),inode:f[6].into(),pathname:f[7].into(),size_kib:n(8),
            rss_kib:n(9),pss_kib:n(10),anonymous_kib:n(11),private_clean_kib:n(12),
            private_dirty_kib:n(13),shared_clean_kib:n(14),shared_dirty_kib:n(15),swap_kib:n(16) };
        out.insert(m.key(),m);
    }
    Ok(out)
}
