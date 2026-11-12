use objc2_core_foundation::{
    kCFAllocatorDefault, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_io_kit::{
    io_object_t, kIOMainPortDefault, IOIteratorNext, IOObjectRelease,
    IORegistryEntryCreateCFProperties, IOServiceGetMatchingServices, IOServiceMatching,
    IO_OBJECT_NULL,
};
use std::ptr::{null_mut, NonNull};

#[derive(Clone, Copy, Default)]
pub(super) struct AcceleratorMetrics {
    pub(super) gpu_usage_percent: Option<f64>,
    pub(super) temperature_celsius: Option<f64>,
    pub(super) fan_speed_rpm: Option<f64>,
}

pub(super) fn sample() -> AcceleratorMetrics {
    let Some(matching) = (unsafe { IOServiceMatching(c"IOAccelerator".as_ptr()) }) else {
        return AcceleratorMetrics::default();
    };
    let matching = unsafe { CFRetained::cast_unchecked::<CFDictionary>(matching) };
    let mut iterator = IO_OBJECT_NULL;
    let result =
        unsafe { IOServiceGetMatchingServices(kIOMainPortDefault, Some(matching), &mut iterator) };
    if result != 0 {
        if iterator != IO_OBJECT_NULL {
            IOObjectRelease(iterator);
        }
        return AcceleratorMetrics::default();
    }
    if iterator == IO_OBJECT_NULL {
        return AcceleratorMetrics::default();
    }

    let iterator = IoObject(iterator);
    let mut metrics = AcceleratorMetrics::default();
    loop {
        let service = IOIteratorNext(iterator.0);
        if service == IO_OBJECT_NULL {
            break;
        }
        let service = IoObject(service);
        if let Some(current) = read_service_metrics(service.0) {
            metrics.gpu_usage_percent =
                max_value(metrics.gpu_usage_percent, current.gpu_usage_percent);
            metrics.temperature_celsius =
                max_value(metrics.temperature_celsius, current.temperature_celsius);
            metrics.fan_speed_rpm = max_value(metrics.fan_speed_rpm, current.fan_speed_rpm);
        }
    }
    metrics
}

fn read_service_metrics(service: io_object_t) -> Option<AcceleratorMetrics> {
    let mut raw_properties = null_mut();
    let result = unsafe {
        IORegistryEntryCreateCFProperties(service, &mut raw_properties, kCFAllocatorDefault, 0)
    };
    if result != 0 {
        release_properties(raw_properties);
        return None;
    }
    let properties = unsafe { CFRetained::from_raw(NonNull::new(raw_properties)?) };
    let properties: CFRetained<CFDictionary<CFString, CFType>> =
        unsafe { CFRetained::cast_unchecked(properties) };
    let performance = properties.get(&CFString::from_static_str("PerformanceStatistics"))?;
    let performance = performance.downcast_ref::<CFDictionary>()?;
    let performance = unsafe { performance.cast_unchecked::<CFString, CFType>() };

    Some(AcceleratorMetrics {
        gpu_usage_percent: first_number(
            performance,
            &[
                "GPU Activity(%)",
                "GPU Core Utilization %",
                "Device Utilization %",
            ],
        ),
        temperature_celsius: first_number(performance, &["Temperature(C)", "Temperature (C)"]),
        fan_speed_rpm: first_number(performance, &["Fan Speed(RPM)", "Fan Speed (RPM)"]),
    })
}

fn first_number(dictionary: &CFDictionary<CFString, CFType>, keys: &[&'static str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        let value = dictionary.get(&CFString::from_static_str(key))?;
        value
            .downcast_ref::<CFNumber>()?
            .as_f64()
            .filter(|number| number.is_finite())
    })
}

fn max_value(current: Option<f64>, next: Option<f64>) -> Option<f64> {
    match (current, next) {
        (Some(current), Some(next)) => Some(current.max(next)),
        (Some(current), None) => Some(current),
        (None, Some(next)) => Some(next),
        (None, None) => None,
    }
}

fn release_properties(properties: *mut CFMutableDictionary) {
    let Some(properties) = NonNull::new(properties) else {
        return;
    };
    drop(unsafe { CFRetained::from_raw(properties) });
}

struct IoObject(io_object_t);

impl Drop for IoObject {
    fn drop(&mut self) {
        IOObjectRelease(self.0);
    }
}
