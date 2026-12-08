use std::fs::File;
use std::io::{BufRead, BufReader};

use super::model::{Mapping, Row};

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

pub(super) fn next_row(reader: &mut impl BufRead, line: &mut String) -> Result<Option<Row>, std::io::Error> {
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
