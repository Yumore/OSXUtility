#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::sync::{Mutex, OnceLock};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::time::Instant;

#[derive(Clone, Copy, Default)]
pub(super) struct MemoryDetails {
    pub(super) active_bytes: Option<u64>,
    pub(super) wired_bytes: Option<u64>,
    pub(super) compressed_bytes: Option<u64>,
    #[cfg(target_os = "windows")]
    pub(super) nonpaged_pool_bytes: Option<u64>,
    pub(super) free_bytes: Option<u64>,
    pub(super) pressure: Option<MemoryPressure>,
    pub(super) swap_in_bytes_per_second: Option<f64>,
    pub(super) swap_out_bytes_per_second: Option<f64>,
}

#[derive(Clone, Copy)]
pub(crate) enum MemoryPressure {
    Normal,
    Warning,
    Critical,
}

impl MemoryPressure {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Warning => "Elevated",
            Self::Critical => "Critical",
        }
    }
}

pub(super) fn sample(total_bytes: u64, used_bytes: u64) -> MemoryDetails {
    let fallback = MemoryDetails {
        free_bytes: Some(total_bytes.saturating_sub(used_bytes)),
        ..MemoryDetails::default()
    };

    #[cfg(target_os = "macos")]
    if let Some(details) = sample_macos(total_bytes) {
        return details;
    }

    #[cfg(target_os = "linux")]
    if let Some(details) = sample_linux(fallback) {
        return details;
    }

    #[cfg(target_os = "windows")]
    if let Some(details) = sample_windows(fallback) {
        return details;
    }

    fallback
}

#[cfg(target_os = "windows")]
fn sample_windows(mut fallback: MemoryDetails) -> Option<MemoryDetails> {
    use std::mem::size_of;

    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};

    let mut performance = PERFORMANCE_INFORMATION::default();
    let structure_size = u32::try_from(size_of::<PERFORMANCE_INFORMATION>()).ok()?;
    performance.cb = structure_size;
    if !unsafe { GetPerformanceInfo(&mut performance, structure_size) }.as_bool() {
        return None;
    }

    let page_size = u64::try_from(performance.PageSize).ok()?;
    if page_size == 0 {
        return None;
    }
    let nonpaged_pages = u64::try_from(performance.KernelNonpaged).ok()?;
    fallback.nonpaged_pool_bytes = Some(nonpaged_pages.saturating_mul(page_size));
    Some(fallback)
}

#[cfg(target_os = "macos")]
fn sample_macos(total_bytes: u64) -> Option<MemoryDetails> {
    use std::mem::MaybeUninit;

    use mach2::{
        mach_init::mach_host_self, mach_port::mach_port_deallocate, traps::mach_task_self,
    };

    struct HostPort(libc::mach_port_t);

    impl Drop for HostPort {
        fn drop(&mut self) {
            unsafe {
                let _ = mach_port_deallocate(mach_task_self(), self.0);
            }
        }
    }

    let host = unsafe { mach_host_self() };
    let _host_port = HostPort(host);
    let mut statistics = MaybeUninit::<libc::vm_statistics64_data_t>::zeroed();
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let result = unsafe {
        libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            statistics.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if result != libc::KERN_SUCCESS || count != libc::HOST_VM_INFO64_COUNT {
        return None;
    }
    let statistics = unsafe { statistics.assume_init() };
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page_size <= 0 || total_bytes == 0 {
        return None;
    }

    let page_size = page_size as u64;
    let active_bytes = u64::from(statistics.active_count).saturating_mul(page_size);
    let wired_bytes = u64::from(statistics.wire_count).saturating_mul(page_size);
    let compressed_bytes = u64::from(statistics.compressor_page_count).saturating_mul(page_size);
    let free_pages =
        u64::from(statistics.free_count).saturating_add(u64::from(statistics.speculative_count));
    let free_bytes = free_pages.saturating_mul(page_size).min(total_bytes);
    let (swap_in_bytes_per_second, swap_out_bytes_per_second) =
        swap_rates(statistics.swapins, statistics.swapouts, page_size);

    Some(MemoryDetails {
        active_bytes: Some(active_bytes),
        wired_bytes: Some(wired_bytes),
        compressed_bytes: Some(compressed_bytes),
        free_bytes: Some(free_bytes),
        pressure: read_macos_pressure(),
        swap_in_bytes_per_second: Some(swap_in_bytes_per_second),
        swap_out_bytes_per_second: Some(swap_out_bytes_per_second),
    })
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
struct SwapCounters {
    input_pages: u64,
    output_pages: u64,
    sampled_at: Instant,
}

#[cfg(target_os = "macos")]
static PREVIOUS_SWAP_COUNTERS: OnceLock<Mutex<Option<SwapCounters>>> = OnceLock::new();

#[cfg(target_os = "macos")]
fn swap_rates(input_pages: u64, output_pages: u64, page_size: u64) -> (f64, f64) {
    calculate_swap_rates(
        &PREVIOUS_SWAP_COUNTERS,
        input_pages,
        output_pages,
        page_size,
    )
}

#[cfg(target_os = "macos")]
fn read_macos_pressure() -> Option<MemoryPressure> {
    use std::ffi::CString;
    use std::ptr::null_mut;

    let name = CString::new("kern.memorystatus_vm_pressure_level").ok()?;
    let mut level = 0_i32;
    let mut size = std::mem::size_of_val(&level);
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut level as *mut i32).cast(),
            &mut size,
            null_mut(),
            0,
        )
    };
    if result != 0 {
        return None;
    }
    Some(match level {
        2 => MemoryPressure::Warning,
        4 => MemoryPressure::Critical,
        _ => MemoryPressure::Normal,
    })
}

#[cfg(target_os = "linux")]
fn sample_linux(mut fallback: MemoryDetails) -> Option<MemoryDetails> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    fallback.active_bytes = read_meminfo_kib(&meminfo, "Active").map(kib_to_bytes);
    fallback.free_bytes = read_meminfo_kib(&meminfo, "MemAvailable")
        .or_else(|| read_meminfo_kib(&meminfo, "MemFree"))
        .map(kib_to_bytes)
        .or(fallback.free_bytes);
    fallback.wired_bytes = None;

    if let Some((input_pages, output_pages)) = read_linux_swap_counters() {
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page_size > 0 {
            let (input_rate, output_rate) = swap_rates(input_pages, output_pages, page_size as u64);
            fallback.swap_in_bytes_per_second = Some(input_rate);
            fallback.swap_out_bytes_per_second = Some(output_rate);
        }
    }

    Some(fallback)
}

#[cfg(target_os = "linux")]
fn read_meminfo_kib(contents: &str, key: &str) -> Option<u64> {
    contents.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name == key)
            .then(|| value.split_ascii_whitespace().next()?.parse::<u64>().ok())
            .flatten()
    })
}

#[cfg(target_os = "linux")]
fn kib_to_bytes(kib: u64) -> u64 {
    kib.saturating_mul(1024)
}

#[cfg(target_os = "linux")]
fn read_linux_swap_counters() -> Option<(u64, u64)> {
    let contents = std::fs::read_to_string("/proc/vmstat").ok()?;
    let mut input_pages = None;
    let mut output_pages = None;
    for line in contents.lines() {
        let mut fields = line.split_ascii_whitespace();
        match fields.next()? {
            "pswpin" => input_pages = fields.next()?.parse::<u64>().ok(),
            "pswpout" => output_pages = fields.next()?.parse::<u64>().ok(),
            _ => {}
        }
        if input_pages.is_some() && output_pages.is_some() {
            break;
        }
    }
    Some((input_pages?, output_pages?))
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
struct SwapCounters {
    input_pages: u64,
    output_pages: u64,
    sampled_at: Instant,
}

#[cfg(target_os = "linux")]
static PREVIOUS_SWAP_COUNTERS: OnceLock<Mutex<Option<SwapCounters>>> = OnceLock::new();

#[cfg(target_os = "linux")]
fn swap_rates(input_pages: u64, output_pages: u64, page_size: u64) -> (f64, f64) {
    calculate_swap_rates(
        &PREVIOUS_SWAP_COUNTERS,
        input_pages,
        output_pages,
        page_size,
    )
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn calculate_swap_rates(
    previous_counters: &OnceLock<Mutex<Option<SwapCounters>>>,
    input_pages: u64,
    output_pages: u64,
    page_size: u64,
) -> (f64, f64) {
    let counters = previous_counters.get_or_init(|| Mutex::new(None));
    let mut previous = counters
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let current = SwapCounters {
        input_pages,
        output_pages,
        sampled_at: Instant::now(),
    };
    let Some(previous_sample) = previous.replace(current) else {
        return (0.0, 0.0);
    };
    let elapsed = current
        .sampled_at
        .duration_since(previous_sample.sampled_at)
        .as_secs_f64();
    if elapsed <= 0.0 {
        return (0.0, 0.0);
    }
    let input_rate = current
        .input_pages
        .checked_sub(previous_sample.input_pages)
        .map(|pages| pages as f64 * page_size as f64 / elapsed)
        .unwrap_or(0.0);
    let output_rate = current
        .output_pages
        .checked_sub(previous_sample.output_pages)
        .map(|pages| pages as f64 * page_size as f64 / elapsed)
        .unwrap_or(0.0);
    (input_rate, output_rate)
}
