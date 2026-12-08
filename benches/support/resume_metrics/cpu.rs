//! Allocation-free process CPU time probes for Linux benchmark samples.
#![expect(
    unsafe_code,
    reason = "the benchmark reads procfs through libc using a fixed stack buffer"
)]

use std::ffi::{c_char, c_int, c_void};
use std::process::Command;

unsafe extern "C" {
    fn open(path: *const c_char, flags: c_int) -> c_int;
    fn read(fd: c_int, buffer: *mut c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
}

/// Reads user plus system CPU ticks without allocating in the measured process.
pub(super) fn ticks() -> Option<u64> {
    // SAFETY: the C string is static and the descriptor is closed on every successful open.
    let descriptor = unsafe { open(c"/proc/self/stat".as_ptr(), 0) };
    if descriptor < 0 {
        return None;
    }
    let mut buffer = [0_u8; 4096];
    // SAFETY: buffer is writable for exactly buffer.len() bytes.
    let count = unsafe { read(descriptor, buffer.as_mut_ptr().cast(), buffer.len()) };
    // SAFETY: descriptor was returned by open above.
    unsafe {
        close(descriptor);
    }
    if count <= 0 {
        return None;
    }
    let contents = &buffer[..count as usize];
    let closing_paren = contents.iter().rposition(|byte| *byte == b')')?;
    let mut fields = contents[closing_paren + 1..]
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|field| !field.is_empty());
    let user = fields
        .nth(11)
        .and_then(|field| std::str::from_utf8(field).ok()?.parse::<u64>().ok())?;
    let system = fields
        .next()
        .and_then(|field| std::str::from_utf8(field).ok()?.parse::<u64>().ok())?;
    Some(user.saturating_add(system))
}

pub(super) fn clock_ticks_per_second() -> Option<u64> {
    let output = Command::new("getconf").arg("CLK_TCK").output().ok()?;
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()
}
