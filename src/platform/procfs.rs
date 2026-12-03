//! Linux process observations. Stack owns parsing and admission policy.
use std::fs::{self, File};
use std::io::{self, BufReader};

pub(crate) const VMA_LIMIT_PATH: &str = "/proc/sys/vm/max_map_count";
pub(crate) const PROCESS_MAPS_PATH: &str = "/proc/self/maps";
pub(crate) const PROCESS_STATM_PATH: &str = "/proc/self/statm";

pub(crate) fn read_file(path: &'static str) -> Result<String, io::Error> {
    fs::read_to_string(path)
}

pub(crate) fn read_vma_limit() -> Result<String, io::Error> {
    read_file(VMA_LIMIT_PATH)
}

pub(crate) fn open_process_maps() -> Result<BufReader<File>, io::Error> {
    File::open(PROCESS_MAPS_PATH).map(BufReader::new)
}

#[cfg(test)]
pub(crate) fn read_process_maps_contents() -> Result<String, io::Error> {
    read_file(PROCESS_MAPS_PATH)
}

pub(crate) fn read_process_statm() -> Result<Option<String>, io::Error> {
    match fs::read_to_string(PROCESS_STATM_PATH) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
