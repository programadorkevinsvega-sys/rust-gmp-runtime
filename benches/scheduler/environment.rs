use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const STACK_SIZE: usize = 32 * 1024;
const SAMPLE_COUNT: usize = 10;

pub(super) fn print() {
    let rustc = Command::new("rustc")
        .arg("-V")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_else(|| "unavailable".to_owned());
    let cpu = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                line.strip_prefix("model name\t: ")
                    .or_else(|| line.strip_prefix("Hardware\t: "))
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| "unavailable".to_owned());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_else(|_| "unavailable".to_owned())
        .trim()
        .to_owned();
    let governor = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .unwrap_or_else(|_| "unavailable".to_owned())
        .trim()
        .to_owned();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();

    println!(
        "scheduler environment timestamp_unix={timestamp} target={}-{} rustc={rustc:?} cpu={cpu:?} kernel={kernel:?} governor={governor:?} commit={} stack_bytes={STACK_SIZE} repetitions={SAMPLE_COUNT}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        option_env!("GIT_COMMIT").unwrap_or("record-with-git-rev-parse")
    );
}
