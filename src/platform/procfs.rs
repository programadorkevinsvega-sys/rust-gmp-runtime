//! Linux process observations. Stack owns parsing and admission policy.
use std::fs;
use std::io;

pub(crate) const VMA_LIMIT_PATH: &str = "/proc/sys/vm/max_map_count";
pub(crate) const PROCESS_MAPS_PATH: &str = "/proc/self/maps";
pub(crate) const PROCESS_STATM_PATH: &str = "/proc/self/statm";

pub(crate) fn read_vma_limit() -> Result<String, io::Error> {
    fs::read_to_string(VMA_LIMIT_PATH)
}

pub(crate) fn read_process_maps() -> Result<String, io::Error> {
    fs::read_to_string(PROCESS_MAPS_PATH)
}

pub(crate) fn read_process_statm() -> Result<String, io::Error> {
    match fs::read_to_string(PROCESS_STATM_PATH) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}
