use super::error::StackError;
use crate::platform::procfs::{self, PROCESS_STATM_PATH};

pub(super) struct ProcessMetrics {
    pub(super) virtual_bytes: Option<u64>,
    pub(super) resident_bytes: Option<u64>,
}

pub(super) fn read_process_metrics(page_size: usize) -> Result<ProcessMetrics, StackError> {
    let Some(contents) = procfs::read_process_statm().map_err(|source| {
        StackError::ProcessMetrics {
            path: PROCESS_STATM_PATH,
            source,
        }
    })?
    else {
        return Ok(ProcessMetrics {
            virtual_bytes: None,
            resident_bytes: None,
        });
    };
    let (virtual_bytes, resident_bytes) = parse_process_memory(&contents, page_size)?;
    Ok(ProcessMetrics {
        virtual_bytes: Some(virtual_bytes),
        resident_bytes: Some(resident_bytes),
    })
}

fn parse_process_memory(contents: &str, page_size: usize) -> Result<(u64, u64), StackError> {
    let mut fields = contents.split_whitespace();
    let virtual_pages = parse_process_pages(fields.next(), PROCESS_STATM_PATH)?;
    let resident_pages = parse_process_pages(fields.next(), PROCESS_STATM_PATH)?;
    let page_size = u64::try_from(page_size).map_err(|source| StackError::IntegerConversion {
        operation: "system page size",
        source,
    })?;
    let virtual_bytes = virtual_pages
        .checked_mul(page_size)
        .ok_or(StackError::MetricsOverflow)?;
    let resident_bytes = resident_pages
        .checked_mul(page_size)
        .ok_or(StackError::MetricsOverflow)?;
    Ok((virtual_bytes, resident_bytes))
}

fn parse_process_pages(value: Option<&str>, path: &'static str) -> Result<u64, StackError> {
    let value = value.ok_or(StackError::MalformedProcessMetrics { path })?;
    value
        .parse()
        .map_err(|source| StackError::ProcessMetricsParse { path, source })
}

#[cfg(test)]
mod tests {
    use super::{StackError, parse_process_memory, parse_process_pages, read_process_metrics};

    #[test]
    fn reads_linux_process_metrics() -> Result<(), StackError> {
        let metrics = read_process_metrics(4096)?;
        if cfg!(target_os = "linux") {
            assert!(metrics.virtual_bytes.is_some());
            assert!(metrics.resident_bytes.is_some());
        }
        Ok(())
    }

    #[test]
    fn rejects_malformed_process_page_counts() {
        assert!(parse_process_pages(None, super::PROCESS_STATM_PATH).is_err());
        assert!(parse_process_pages(Some("bad"), super::PROCESS_STATM_PATH).is_err());
        assert!(matches!(
            parse_process_pages(Some("42"), super::PROCESS_STATM_PATH),
            Ok(42)
        ));
    }

    #[test]
    fn converts_process_pages_without_losing_units() -> Result<(), StackError> {
        assert_eq!(parse_process_memory("10 4 0 0", 4096)?, (40960, 16384));
        Ok(())
    }
}
