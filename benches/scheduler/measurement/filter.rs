use std::error::Error;
use std::io::{Error as IoError, ErrorKind};

pub(crate) fn parse_filter(
    value: Option<&str>,
    name: &str,
) -> Result<Option<usize>, Box<dyn Error>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let parsed = value.parse::<usize>().map_err(|error| {
        IoError::new(
            ErrorKind::InvalidInput,
            format!("{name} must be a positive integer: {error}"),
        )
    })?;
    if parsed == 0 {
        return Err(Box::new(IoError::new(
            ErrorKind::InvalidInput,
            format!("{name} must be greater than zero"),
        )));
    }
    Ok(Some(parsed))
}

pub(crate) fn select_load_points(
    loads: &[(usize, &'static str)],
    requested: Option<usize>,
) -> Result<Vec<(usize, &'static str)>, Box<dyn Error>> {
    match requested {
        Some(task_count) => loads
            .iter()
            .copied()
            .find(|(available, _)| *available == task_count)
            .map(|load| vec![load])
            .ok_or_else(|| {
                Box::new(IoError::new(
                    ErrorKind::InvalidInput,
                    format!("task count {task_count} is unavailable in this benchmark mode"),
                )) as Box<dyn Error>
            }),
        None => Ok(loads.to_vec()),
    }
}

pub(crate) fn select_worker_counts(
    workers: &[usize],
    requested: Option<usize>,
) -> Result<Vec<usize>, Box<dyn Error>> {
    match requested {
        Some(worker_count) => workers
            .iter()
            .copied()
            .find(|available| *available == worker_count)
            .map(|worker| vec![worker])
            .ok_or_else(|| {
                Box::new(IoError::new(
                    ErrorKind::InvalidInput,
                    format!("worker count {worker_count} is unavailable for this task count"),
                )) as Box<dyn Error>
            }),
        None => Ok(workers.to_vec()),
    }
}
