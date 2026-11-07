use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA,
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};

const MAX_COUNTER_ARRAY_BYTES: u32 = 1024 * 1024;
const MAX_COUNTER_ARRAY_ITEMS: u32 = 8192;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowsPerformanceSample {
    pub per_core_cpu_percent: Vec<f64>,
    pub disk_read_bytes_per_sec: Option<f64>,
    pub disk_write_bytes_per_sec: Option<f64>,
    pub disk_reads_per_sec: Option<f64>,
    pub disk_writes_per_sec: Option<f64>,
    pub network_rx_bytes_per_sec: Option<f64>,
    pub network_tx_bytes_per_sec: Option<f64>,
}

pub struct WindowsPerformanceCounters {
    query: isize,
    per_core_cpu: Option<isize>,
    disk_read: Option<isize>,
    disk_write: Option<isize>,
    disk_reads: Option<isize>,
    disk_writes: Option<isize>,
    network_rx: Option<isize>,
    network_tx: Option<isize>,
}

impl WindowsPerformanceCounters {
    pub fn new() -> Result<Self, String> {
        let mut query = 0isize;
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if status != 0 || query == 0 {
            if query != 0 {
                unsafe { PdhCloseQuery(query) };
            }
            return Err(format!("打开 Windows 性能计数器失败，错误码 {status:#x}。"));
        }
        Ok(Self {
            query,
            per_core_cpu: add_counter(query, r"\Processor(*)\% Processor Time"),
            disk_read: add_counter(query, r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            disk_write: add_counter(query, r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            disk_reads: add_counter(query, r"\PhysicalDisk(_Total)\Disk Reads/sec"),
            disk_writes: add_counter(query, r"\PhysicalDisk(_Total)\Disk Writes/sec"),
            network_rx: add_counter(query, r"\Network Interface(*)\Bytes Received/sec"),
            network_tx: add_counter(query, r"\Network Interface(*)\Bytes Sent/sec"),
        })
    }

    pub fn sample(&mut self) -> WindowsPerformanceSample {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return WindowsPerformanceSample::default();
        }
        WindowsPerformanceSample {
            per_core_cpu_percent: sort_core_values(
                self.per_core_cpu
                    .and_then(read_formatted_array)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            ),
            disk_read_bytes_per_sec: self.disk_read.and_then(read_formatted_scalar),
            disk_write_bytes_per_sec: self.disk_write.and_then(read_formatted_scalar),
            disk_reads_per_sec: self.disk_reads.and_then(read_formatted_scalar),
            disk_writes_per_sec: self.disk_writes.and_then(read_formatted_scalar),
            network_rx_bytes_per_sec: self
                .network_rx
                .and_then(read_formatted_array)
                .and_then(sum_values),
            network_tx_bytes_per_sec: self
                .network_tx
                .and_then(read_formatted_array)
                .and_then(sum_values),
        }
    }
}

impl Drop for WindowsPerformanceCounters {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
            self.query = 0;
        }
    }
}

fn add_counter(query: isize, path: &str) -> Option<isize> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut counter = 0isize;
    let status =
        unsafe { PdhAddEnglishCounterW(query, PCWSTR::from_raw(path.as_ptr()), 0, &mut counter) };
    (status == 0 && counter != 0).then_some(counter)
}

fn read_formatted_scalar(counter: isize) -> Option<f64> {
    let mut value = PDH_FMT_COUNTERVALUE::default();
    let status = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) };
    (status == 0).then(|| formatted_value(value)).flatten()
}

fn read_formatted_array(counter: isize) -> Option<Vec<(String, f64)>> {
    let mut buffer_size = 0u32;
    let mut item_count = 0u32;
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            None,
        )
    };
    if status != PDH_MORE_DATA
        || item_count == 0
        || item_count > MAX_COUNTER_ARRAY_ITEMS
        || buffer_size == 0
        || buffer_size > MAX_COUNTER_ARRAY_BYTES
    {
        return None;
    }
    let word_count = (buffer_size as usize).div_ceil(size_of::<u64>());
    let mut buffer = vec![0u64; word_count];
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            Some(buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()),
        )
    };
    if status != 0
        || buffer_size as usize > buffer.len() * size_of::<u64>()
        || item_count > MAX_COUNTER_ARRAY_ITEMS
        || item_count as usize
            > buffer.len() * size_of::<u64>() / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()
    {
        return None;
    }
    let items = unsafe {
        std::slice::from_raw_parts(
            buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
            item_count as usize,
        )
    };
    Some(
        items
            .iter()
            .filter_map(|item| {
                let name = unsafe { item.szName.to_string().ok() }?;
                Some((name, formatted_value(item.FmtValue)?))
            })
            .collect(),
    )
}

fn formatted_value(value: PDH_FMT_COUNTERVALUE) -> Option<f64> {
    if !matches!(value.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
        return None;
    }
    let value = unsafe { value.Anonymous.doubleValue };
    (value.is_finite() && value >= 0.0).then_some(value)
}

fn sum_values(values: Vec<(String, f64)>) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        let total = values.iter().map(|(_, value)| value).sum::<f64>();
        total.is_finite().then_some(total)
    }
}

fn sort_core_values(mut values: Vec<(String, f64)>) -> Vec<f64> {
    values.retain(|(name, _)| name != "_Total");
    values.sort_by(|left, right| {
        left.0
            .parse::<usize>()
            .unwrap_or(usize::MAX)
            .cmp(&right.0.parse::<usize>().unwrap_or(usize::MAX))
            .then(left.0.cmp(&right.0))
    });
    values
        .into_iter()
        .map(|(_, value)| value.clamp(0.0, 100.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{formatted_value, sort_core_values, sum_values};
    use windows::Win32::System::Performance::{
        PDH_CSTATUS_INVALID_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE,
        PDH_FMT_COUNTERVALUE_0,
    };

    #[test]
    fn rejects_invalid_counter_status_and_nonfinite_values() {
        let value = PDH_FMT_COUNTERVALUE {
            CStatus: PDH_CSTATUS_VALID_DATA,
            Anonymous: PDH_FMT_COUNTERVALUE_0 { doubleValue: 12.5 },
        };
        assert_eq!(formatted_value(value), Some(12.5));
        assert_eq!(
            formatted_value(PDH_FMT_COUNTERVALUE {
                CStatus: PDH_CSTATUS_INVALID_DATA,
                ..value
            }),
            None
        );
        assert_eq!(
            formatted_value(PDH_FMT_COUNTERVALUE {
                Anonymous: PDH_FMT_COUNTERVALUE_0 {
                    doubleValue: f64::NAN
                },
                ..value
            }),
            None
        );
    }

    #[test]
    fn aggregates_network_interfaces_and_preserves_missing_values() {
        assert_eq!(
            sum_values(vec![("eth0".to_owned(), 10.0), ("Wi-Fi".to_owned(), 5.0)]),
            Some(15.0)
        );
        assert_eq!(sum_values(Vec::new()), None);
        assert_eq!(
            sum_values(vec![("a".to_owned(), f64::MAX), ("b".to_owned(), f64::MAX),]),
            None
        );
    }

    #[test]
    fn sorts_core_counter_instances_numerically_and_ignores_aggregate() {
        assert_eq!(
            sort_core_values(vec![
                ("10".to_owned(), 10.0),
                ("_Total".to_owned(), 99.0),
                ("2".to_owned(), 2.0),
                ("11".to_owned(), 120.0),
            ]),
            vec![2.0, 10.0, 100.0]
        );
    }

    #[test]
    fn collects_live_cpu_disk_and_network_counters() {
        let Ok(mut counters) = super::WindowsPerformanceCounters::new() else {
            panic!("Windows PDH query should be available on the test host");
        };
        let _ = counters.sample();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let sample = counters.sample();
        assert!(!sample.per_core_cpu_percent.is_empty());
        assert!(sample
            .per_core_cpu_percent
            .iter()
            .all(|value| (0.0..=100.0).contains(value)));
        assert!(sample.disk_read_bytes_per_sec.is_some());
        assert!(sample.disk_write_bytes_per_sec.is_some());
        assert!(sample.disk_reads_per_sec.is_some());
        assert!(sample.disk_writes_per_sec.is_some());
        assert!(sample.network_rx_bytes_per_sec.is_some());
        assert!(sample.network_tx_bytes_per_sec.is_some());
    }
}
