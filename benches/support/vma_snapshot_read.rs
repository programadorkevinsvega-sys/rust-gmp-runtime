use std::fs::File;
use std::io::{BufRead, BufReader};

use super::vma_snapshot_model::{Mapping, Row};

pub(super) fn parse_smaps() -> Result<Vec<Mapping>, std::io::Error> {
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
            if let Some(mapping) = current.take() {
                out.push(mapping);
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
        let Some(mapping) = current.as_mut() else {
            continue;
        };
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let value = raw
            .split_whitespace()
            .next()
            .and_then(|part| part.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "Size" => mapping.size = value,
            "Rss" => mapping.rss = value,
            "Pss" => mapping.pss = value,
            "Pss_Anon" => mapping.pss_anon = value,
            "Pss_File" => mapping.pss_file = value,
            "Pss_Shmem" => mapping.pss_shmem = value,
            "Anonymous" => mapping.anonymous = value,
            "Private_Clean" => mapping.private_clean = value,
            "Private_Dirty" => mapping.private_dirty = value,
            "Shared_Clean" => mapping.shared_clean = value,
            "Shared_Dirty" => mapping.shared_dirty = value,
            "Swap" => mapping.swap = value,
            _ => {}
        }
    }
    if let Some(mapping) = current {
        out.push(mapping);
    }
    Ok(out)
}

#[derive(Default)]
pub(super) struct Row {
    pub(super) range: String,
    pub(super) size: u64,
    pub(super) rss: u64,
    pub(super) pss: u64,
    pub(super) category: String,
}

pub(super) fn next_row(
    reader: &mut impl BufRead,
    line: &mut String,
) -> Result<Option<Row>, std::io::Error> {
    loop {
        line.clear();
        if reader.read_line(line)? == 0 {
            return Ok(None);
        }
        if line.starts_with("phase\t") {
            continue;
        }
        let fields: Vec<_> = line.trim_end().split('\t').collect();
        if fields.len() != 20 {
            continue;
        }
        let number = |index: usize| fields[index].parse::<u64>().unwrap_or(0);
        return Ok(Some(Row {
            range: fields[2].to_owned(),
            category: fields[1].to_owned(),
            size: number(8),
            rss: number(9),
            pss: number(10),
        }));
    }
}
