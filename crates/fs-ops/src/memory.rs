/// Total physical RAM reported by the operating system, excluding swap.
/// Returns `None` if the system cannot report a positive capacity.
pub fn physical_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        parse_mem_total(&std::fs::read_to_string("/proc/meminfo").ok()?)
    }
    #[cfg(target_os = "macos")]
    {
        let mut bytes = 0_u64;
        let mut len = size_of::<u64>();
        // SAFETY: hw.memsize returns a u64. Both output pointers are valid
        // for this call and a null new value makes this a read-only query.
        let result = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut bytes).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        (result == 0 && len == size_of::<u64>() && bytes > 0).then_some(bytes)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: status is writable and dwLength describes the full buffer.
        let result = unsafe { GlobalMemoryStatusEx(&mut status) };
        (result != 0 && status.ullTotalPhys > 0).then_some(status.ullTotalPhys)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_mem_total(meminfo: &str) -> Option<u64> {
    let mut fields = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .split_ascii_whitespace();
    let kib = fields.next()?.parse::<u64>().ok()?;
    // Linux labels binary kibibytes as kB in /proc/meminfo.
    if kib == 0 || fields.next()? != "kB" || fields.next().is_some() {
        return None;
    }
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::parse_mem_total;

    #[test]
    fn converts_only_total_ram_to_bytes() {
        let info =
            "MemFree: 128 kB\nMemAvailable: 512 kB\nMemTotal:\t  33554432 kB\nSwapTotal: 4096 kB\n";
        assert_eq!(parse_mem_total(info), Some(32 * 1024 * 1024 * 1024));
    }

    #[test]
    fn rejects_missing_malformed_or_overflowing_totals() {
        for info in [
            "",
            "MemAvailable: 512 kB\nSwapTotal: 4096 kB",
            "OtherMemTotal: 128 kB",
            "MemTotal:",
            "MemTotal: 0 kB",
            "MemTotal: -1 kB",
            "MemTotal: unknown kB",
            "MemTotal: 1024",
            "MemTotal: 1024 MB",
            "MemTotal: 1024 kB extra",
            "MemTotal: 18014398509481984 kB",
        ] {
            assert_eq!(parse_mem_total(info), None, "{info:?}");
        }
    }
}
