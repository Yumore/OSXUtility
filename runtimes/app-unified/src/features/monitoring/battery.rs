#[cfg(target_os = "macos")]
use std::sync::{Mutex, OnceLock};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
#[path = "battery_windows.rs"]
mod windows_battery;

#[derive(Clone, Copy)]
pub(crate) struct BatteryStatus {
    pub capacity_percent: f64,
    pub is_charging: bool,
    pub is_plugged_in: bool,
    pub estimated_time_minutes: Option<u64>,
    pub cycle_count: Option<u64>,
    pub health_percent: Option<f64>,
}

pub(super) fn sample() -> Option<BatteryStatus> {
    #[cfg(target_os = "macos")]
    return sample_macos_cached();

    #[cfg(target_os = "linux")]
    return sample_linux();

    #[cfg(target_os = "windows")]
    return sample_windows();

    #[allow(unreachable_code)]
    None
}

#[cfg(target_os = "macos")]
static BATTERY_CACHE: OnceLock<Mutex<Option<(Instant, Option<BatteryStatus>)>>> = OnceLock::new();

#[cfg(target_os = "macos")]
fn sample_macos_cached() -> Option<BatteryStatus> {
    let cache = BATTERY_CACHE.get_or_init(|| Mutex::new(None));
    let mut cache = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((sampled_at, cached)) = *cache {
        if sampled_at.elapsed() < Duration::from_secs(15) {
            return cached;
        }
    }
    let current = read_macos_battery();
    *cache = Some((Instant::now(), current));
    current
}

#[cfg(target_os = "macos")]
fn read_macos_battery() -> Option<BatteryStatus> {
    use objc2_core_foundation::{
        kCFAllocatorDefault, CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString,
        CFType,
    };
    use objc2_io_kit::{
        kIOMainPortDefault, IOObjectRelease, IOPSCopyPowerSourcesInfo, IOPSCopyPowerSourcesList,
        IOPSGetPowerSourceDescription, IORegistryEntryCreateCFProperty,
        IOServiceGetMatchingService, IOServiceMatching, IO_OBJECT_NULL,
    };

    let power_sources = IOPSCopyPowerSourcesInfo()?;
    let sources = unsafe { IOPSCopyPowerSourcesList(Some(&power_sources))? };
    let sources: CFRetained<CFArray<CFType>> = unsafe { CFRetained::cast_unchecked(sources) };
    for index in 0..sources.len() {
        let Some(source) = sources.get(index) else {
            continue;
        };
        let Some(description) =
            (unsafe { IOPSGetPowerSourceDescription(Some(&power_sources), Some(&source)) })
        else {
            continue;
        };
        let description: CFRetained<CFDictionary<CFString, CFType>> =
            unsafe { CFRetained::cast_unchecked(description) };
        if dictionary_string(&description, "Type").as_deref() != Some("InternalBattery") {
            continue;
        }
        let (Some(current_capacity), Some(maximum_capacity)) = (
            dictionary_number(&description, "Current Capacity"),
            dictionary_number(&description, "Max Capacity"),
        ) else {
            continue;
        };
        if maximum_capacity <= 0.0 {
            continue;
        }

        let is_charging = dictionary_value(&description, "Is Charging")
            .and_then(|value| {
                value
                    .downcast_ref::<CFBoolean>()
                    .map(CFBoolean::as_bool)
                    .or_else(|| {
                        value
                            .downcast_ref::<CFNumber>()
                            .and_then(CFNumber::as_i64)
                            .map(|number| number != 0)
                    })
            })
            .unwrap_or(false);
        let is_plugged_in = dictionary_string(&description, "Power Source State")
            .is_some_and(|state| state == "AC Power");
        let time_key = if is_charging {
            "Time to Full Charge"
        } else {
            "Time to Empty"
        };
        let estimated_time_minutes = dictionary_number(&description, time_key)
            .filter(|minutes| *minutes > 0.0)
            .map(|minutes| minutes as u64);

        let matching = unsafe { IOServiceMatching(c"AppleSmartBattery".as_ptr()) };
        let smart_battery = matching.map(|matching| unsafe {
            IOServiceGetMatchingService(
                kIOMainPortDefault,
                Some(CFRetained::cast_unchecked(matching)),
            )
        });
        let (cycle_count, health_percent) = smart_battery
            .filter(|service| *service != IO_OBJECT_NULL)
            .map(|service| {
                let _service = IoObject(service);
                let cycle_count = io_registry_number(service, "CycleCount")
                    .filter(|value| *value >= 0.0)
                    .map(|value| value as u64);
                let design_capacity = io_registry_number(service, "DesignCapacity");
                let full_capacity = io_registry_number(service, "AppleRawMaxCapacity")
                    .or_else(|| io_registry_number(service, "MaxCapacity"));
                let health = design_capacity
                    .filter(|value| *value > 0.0)
                    .zip(full_capacity)
                    .map(|(design, full)| (full / design * 100.0).clamp(0.0, 100.0));
                (cycle_count, health)
            })
            .unwrap_or((None, None));

        return Some(BatteryStatus {
            capacity_percent: (current_capacity / maximum_capacity * 100.0).clamp(0.0, 100.0),
            is_charging,
            is_plugged_in,
            estimated_time_minutes,
            cycle_count,
            health_percent,
        });
    }
    fn dictionary_value(
        dictionary: &CFDictionary<CFString, CFType>,
        key: &str,
    ) -> Option<CFRetained<CFType>> {
        dictionary.get(&CFString::from_str(key))
    }

    fn dictionary_string(dictionary: &CFDictionary<CFString, CFType>, key: &str) -> Option<String> {
        dictionary_value(dictionary, key)?
            .downcast_ref::<CFString>()
            .map(ToString::to_string)
    }

    fn dictionary_number(dictionary: &CFDictionary<CFString, CFType>, key: &str) -> Option<f64> {
        dictionary_value(dictionary, key)?
            .downcast_ref::<CFNumber>()?
            .as_f64()
            .filter(|value| value.is_finite())
    }

    fn io_registry_number(service: u32, key: &str) -> Option<f64> {
        let key = CFString::from_str(key);
        let value = unsafe {
            IORegistryEntryCreateCFProperty(service, Some(&key), kCFAllocatorDefault, 0)
        }?;
        value
            .downcast_ref::<CFNumber>()?
            .as_f64()
            .filter(|number| number.is_finite())
    }

    struct IoObject(u32);

    impl Drop for IoObject {
        fn drop(&mut self) {
            let _ = IOObjectRelease(self.0);
        }
    }

    None
}

#[cfg(target_os = "linux")]
fn sample_linux() -> Option<BatteryStatus> {
    let mut battery_paths = std::fs::read_dir("/sys/class/power_supply")
        .ok()?
        .take(64)
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            (read_trimmed(&path.join("type")).as_deref() == Some("Battery")).then_some(path)
        })
        .collect::<Vec<_>>();
    battery_paths.sort();
    let battery = battery_paths.first()?;
    let capacity_percent = read_number(&battery.join("capacity"))?.clamp(0.0, 100.0);
    let status = read_trimmed(&battery.join("status")).unwrap_or_default();
    let is_charging = status.eq_ignore_ascii_case("charging");
    let is_plugged_in = read_dir_power_online();
    let estimated_time_minutes = linux_time_remaining_minutes(battery, is_charging);
    let health_percent = capacity_ratio(
        read_number(&battery.join("energy_full")),
        read_number(&battery.join("energy_full_design")),
    )
    .or_else(|| {
        capacity_ratio(
            read_number(&battery.join("charge_full")),
            read_number(&battery.join("charge_full_design")),
        )
    });
    let cycle_count = read_number(&battery.join("cycle_count"))
        .filter(|value| *value >= 0.0)
        .map(|value| value as u64);

    Some(BatteryStatus {
        capacity_percent,
        is_charging,
        is_plugged_in,
        estimated_time_minutes,
        cycle_count,
        health_percent,
    })
}

#[cfg(target_os = "linux")]
fn read_dir_power_online() -> bool {
    std::fs::read_dir("/sys/class/power_supply")
        .ok()
        .into_iter()
        .flatten()
        .take(64)
        .filter_map(Result::ok)
        .any(|entry| {
            let path = entry.path();
            let source_type = read_trimmed(&path.join("type")).unwrap_or_default();
            source_type != "Battery" && read_trimmed(&path.join("online")).as_deref() == Some("1")
        })
}

#[cfg(target_os = "linux")]
fn linux_time_remaining_minutes(battery: &std::path::Path, is_charging: bool) -> Option<u64> {
    let direct_key = if is_charging {
        "time_to_full_now"
    } else {
        "time_to_empty_now"
    };
    if let Some(seconds) = read_number(&battery.join(direct_key)).filter(|value| *value > 0.0) {
        return Some((seconds / 60.0) as u64);
    }

    let energy_remaining = if is_charging {
        read_number(&battery.join("energy_full"))
    } else {
        read_number(&battery.join("energy_now"))
    };
    let power_now = read_number(&battery.join("power_now"));
    if let (Some(remaining), Some(power)) = (energy_remaining, power_now) {
        if power > 0.0 {
            return Some((remaining / power * 60.0) as u64);
        }
    }

    let charge_remaining = if is_charging {
        read_number(&battery.join("charge_full"))
    } else {
        read_number(&battery.join("charge_now"))
    }?;
    let current = read_number(&battery.join("current_now"))?;
    (current > 0.0).then_some((charge_remaining / current * 60.0) as u64)
}

#[cfg(target_os = "linux")]
fn capacity_ratio(full: Option<f64>, design: Option<f64>) -> Option<f64> {
    let full = full?;
    let design = design?;
    (full >= 0.0 && design > 0.0).then_some((full / design * 100.0).clamp(0.0, 100.0))
}

#[cfg(target_os = "linux")]
fn read_number(path: &std::path::Path) -> Option<f64> {
    read_trimmed(path)?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

#[cfg(target_os = "linux")]
fn read_trimmed(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_owned())
}

#[cfg(target_os = "windows")]
fn sample_windows() -> Option<BatteryStatus> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    let mut status = SYSTEM_POWER_STATUS::default();
    if !unsafe { GetSystemPowerStatus(&mut status) }.as_bool() || status.BatteryFlag & 0x80 != 0 {
        return None;
    }
    let capacity_percent =
        (status.BatteryLifePercent != u8::MAX).then_some(f64::from(status.BatteryLifePercent))?;
    let is_charging = status.BatteryFlag & 0x08 != 0;
    let remaining_seconds = if is_charging {
        status.BatteryFullLifeTime
    } else {
        status.BatteryLifeTime
    };
    let (cycle_count, health_percent) = windows_battery::battery_health_and_cycles();

    Some(BatteryStatus {
        capacity_percent,
        is_charging,
        is_plugged_in: status.ACLineStatus == 1,
        estimated_time_minutes: (remaining_seconds > 0 && remaining_seconds != u32::MAX)
            .then_some(u64::from(remaining_seconds / 60)),
        cycle_count,
        health_percent,
    })
}
