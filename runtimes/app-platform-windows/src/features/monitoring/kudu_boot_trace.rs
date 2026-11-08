use app_core::kudu_startup::{
    derive_display_name, StartupBootEntry, StartupBootTrace, StartupImpact,
};

#[cfg(windows)]
const MAX_EVENT_XML_BYTES: u32 = 1024 * 1024;

#[cfg(windows)]
const MAX_APPLICATION_EVENTS: usize = 50;

#[cfg(windows)]
const EVENT_CHANNEL: &str = "Microsoft-Windows-Diagnostics-Performance/Operational";

#[cfg(windows)]
enum BootTraceQueryError {
    AccessDenied,
    Failure(String),
}

#[cfg(windows)]
struct EventLogHandle(windows::Win32::System::EventLog::EVT_HANDLE);

#[cfg(windows)]
impl Drop for EventLogHandle {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::EventLog::EvtClose(self.0) };
    }
}

#[cfg(windows)]
pub(super) fn read_boot_trace() -> Result<StartupBootTrace, String> {
    let boot_events = match query_event_xml("*[System[EventID=100]]", 1) {
        Ok(events) => events,
        Err(BootTraceQueryError::AccessDenied) => {
            return Ok(StartupBootTrace {
                needs_admin: true,
                ..StartupBootTrace::default()
            });
        }
        Err(BootTraceQueryError::Failure(error)) => return Err(error),
    };
    let application_events = query_event_xml(
        "*[System[EventID=101 or EventID=102 or EventID=103 or EventID=106 or EventID=109]]",
        MAX_APPLICATION_EVENTS,
    )
    .unwrap_or_default();
    Ok(build_boot_trace(&boot_events, &application_events))
}

#[cfg(windows)]
fn query_event_xml(query: &str, max_events: usize) -> Result<Vec<String>, BootTraceQueryError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::EventLog::{
        EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EVT_HANDLE,
    };

    let channel = wide(EVENT_CHANNEL);
    let query = wide(query);
    let query_handle = unsafe {
        EvtQuery(
            EVT_HANDLE(0),
            PCWSTR::from_raw(channel.as_ptr()),
            PCWSTR::from_raw(query.as_ptr()),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }
    .map_err(classify_event_log_error)?;
    let query_handle = EventLogHandle(query_handle);
    let mut results = Vec::with_capacity(max_events.min(MAX_APPLICATION_EVENTS));

    while results.len() < max_events {
        let mut raw_events = [0isize; 1];
        let mut returned = 0u32;
        let succeeded = unsafe { EvtNext(query_handle.0, &mut raw_events, 0, 0, &mut returned) };
        if !succeeded.as_bool() {
            let error = unsafe { GetLastError() };
            if error == ERROR_NO_MORE_ITEMS {
                break;
            }
            return Err(classify_win32_error(error.0));
        }
        if returned == 0 {
            break;
        }
        let event = EventLogHandle(EVT_HANDLE(raw_events[0]));
        results.push(render_event_xml(event.0)?);
    }
    Ok(results)
}

#[cfg(windows)]
fn render_event_xml(
    event: windows::Win32::System::EventLog::EVT_HANDLE,
) -> Result<String, BootTraceQueryError> {
    use windows::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER};
    use windows::Win32::System::EventLog::{EvtRender, EvtRenderEventXml, EVT_HANDLE};

    let mut buffer_bytes = 0u32;
    let mut property_count = 0u32;
    let first_result = unsafe {
        EvtRender(
            EVT_HANDLE(0),
            event,
            EvtRenderEventXml.0,
            0,
            None,
            &mut buffer_bytes,
            &mut property_count,
        )
    };
    if first_result.as_bool() {
        return Err(BootTraceQueryError::Failure(
            "Windows 启动事件返回了空的 XML 缓冲区。".to_owned(),
        ));
    }
    let first_error = unsafe { GetLastError() };
    if first_error != ERROR_INSUFFICIENT_BUFFER {
        return Err(classify_win32_error(first_error.0));
    }
    if buffer_bytes == 0 || buffer_bytes > MAX_EVENT_XML_BYTES {
        return Err(BootTraceQueryError::Failure(format!(
            "Windows 启动事件 XML 超过 {} KiB 限制。",
            MAX_EVENT_XML_BYTES / 1024
        )));
    }
    let mut buffer = vec![0u16; buffer_bytes.div_ceil(2) as usize];
    let rendered = unsafe {
        EvtRender(
            EVT_HANDLE(0),
            event,
            EvtRenderEventXml.0,
            buffer_bytes,
            Some(buffer.as_mut_ptr().cast()),
            &mut buffer_bytes,
            &mut property_count,
        )
    };
    if !rendered.as_bool() {
        return Err(classify_win32_error(unsafe { GetLastError() }.0));
    }
    let units = (buffer_bytes as usize / 2).min(buffer.len());
    let xml = String::from_utf16_lossy(&buffer[..units]);
    Ok(xml.trim_end_matches('\0').to_owned())
}

#[cfg(windows)]
fn classify_event_log_error(error: windows::core::Error) -> BootTraceQueryError {
    if error.code().0 as u32 == 0x8007_0005 {
        BootTraceQueryError::AccessDenied
    } else {
        BootTraceQueryError::Failure(format!(
            "读取 Windows 启动性能事件失败（HRESULT 0x{:08X}）：{error}",
            error.code().0 as u32
        ))
    }
}

#[cfg(windows)]
fn classify_win32_error(code: u32) -> BootTraceQueryError {
    if code == 5 {
        BootTraceQueryError::AccessDenied
    } else {
        BootTraceQueryError::Failure(format!("读取 Windows 启动性能事件失败（Win32 {code}）。"))
    }
}

#[cfg(windows)]
fn build_boot_trace(boot_events: &[String], application_events: &[String]) -> StartupBootTrace {
    let mut trace = StartupBootTrace::default();
    if let Some(boot) = boot_events.first() {
        trace.total_boot_ms = xml_data_value(boot, "BootTime")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        trace.main_path_ms = xml_data_value(boot, "MainPathBootTime")
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        trace.last_boot_date = xml_attribute_value(boot, "TimeCreated", "SystemTime")
            .filter(|value| value.len() <= 64);
    }

    let mut seen = std::collections::HashSet::new();
    for event in application_events {
        let Some(name) = xml_data_value(event, "Name") else {
            continue;
        };
        if name.is_empty() || name.len() > 4096 {
            continue;
        }
        let delay_ms = xml_data_value(event, "TotalTime")
            .or_else(|| xml_data_value(event, "DegradationTime"))
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        if delay_ms == 0 {
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let display_path = xml_data_value(event, "FriendlyName")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| name.clone());
        let impact = if delay_ms > 3000 {
            StartupImpact::High
        } else if delay_ms > 1000 {
            StartupImpact::Medium
        } else {
            StartupImpact::Low
        };
        trace.entries.push(StartupBootEntry {
            display_name: derive_display_name(&name, &display_path),
            name,
            delay_ms,
            source: None,
            impact,
        });
    }
    trace
        .entries
        .sort_by_key(|entry| std::cmp::Reverse(entry.delay_ms));
    trace.startup_apps_ms = trace
        .entries
        .iter()
        .fold(0u64, |sum, item| sum.saturating_add(item.delay_ms));
    trace.available = trace.total_boot_ms > 0 || !trace.entries.is_empty();
    trace
}

#[cfg(windows)]
fn xml_data_value(xml: &str, name: &str) -> Option<String> {
    let name_double_quoted = format!("Name=\"{name}\"");
    let name_single_quoted = format!("Name='{name}'");
    let position = xml
        .find(&name_double_quoted)
        .or_else(|| xml.find(&name_single_quoted))?;
    let opening_end = xml[position..].find('>')? + position;
    let closing_start = xml[opening_end + 1..].find("</Data>")? + opening_end + 1;
    let value = xml_decode_entities(&xml[opening_end + 1..closing_start]);
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(windows)]
fn xml_attribute_value(xml: &str, element: &str, attribute: &str) -> Option<String> {
    let element_start = xml.find(&format!("<{element}"))?;
    let element_end = xml[element_start..].find('>')? + element_start;
    let attributes = &xml[element_start..element_end];
    let double = format!("{attribute}=\"");
    let single = format!("{attribute}='");
    let (position, quote) = if let Some(position) = attributes.find(&double) {
        (position + double.len(), '"')
    } else {
        (attributes.find(&single)? + single.len(), '\'')
    };
    let end = attributes[position..].find(quote)? + position;
    Some(xml_decode_entities(&attributes[position..end]))
}

#[cfg(windows)]
fn xml_decode_entities(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        let after_ampersand = &rest[start + 1..];
        let Some(end) = after_ampersand.find(';').filter(|end| *end <= 12) else {
            output.push('&');
            rest = after_ampersand;
            continue;
        };
        let entity = &after_ampersand[..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(character) = decoded {
            output.push(character);
        } else {
            output.push('&');
            output.push_str(entity);
            output.push(';');
        }
        rest = &after_ampersand[end + 1..];
    }
    output.push_str(rest);
    output
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn parses_boot_values_and_latest_application_events() {
        let boot = r#"<Event><System><TimeCreated SystemTime="2025-06-15T10:30:00.000Z"/></System><EventData><Data Name="BootTime">15000</Data><Data Name="MainPathBootTime">8000</Data></EventData></Event>"#.to_owned();
        let events = vec![
            r#"<EventData><Data Name="Name">Discord</Data><Data Name="TotalTime">5000</Data><Data Name="FriendlyName">C:\Discord\Discord.exe</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">discord</Data><Data Name="TotalTime">3000</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">Spotify</Data><Data Name="DegradationTime">2000</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">Fast App</Data><Data Name="TotalTime">1000</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">Zero</Data><Data Name="TotalTime">0</Data></EventData>"#.to_owned(),
        ];

        let trace = build_boot_trace(&[boot], &events);

        assert!(trace.available);
        assert_eq!(trace.total_boot_ms, 15_000);
        assert_eq!(trace.main_path_ms, 8_000);
        assert_eq!(
            trace.last_boot_date.as_deref(),
            Some("2025-06-15T10:30:00.000Z")
        );
        assert_eq!(trace.startup_apps_ms, 8_000);
        assert_eq!(trace.entries.len(), 3);
        assert_eq!(trace.entries[0].name, "Discord");
        assert_eq!(trace.entries[0].delay_ms, 5_000);
        assert_eq!(trace.entries[0].impact, StartupImpact::High);
        assert_eq!(trace.entries[1].impact, StartupImpact::Medium);
        assert_eq!(trace.entries[2].impact, StartupImpact::Low);
        assert_eq!(trace.entries[0].source, None);
    }

    #[test]
    fn decodes_xml_entities_and_ignores_malformed_application_records() {
        let events = vec![
            r#"<EventData><Data Name="Name">A &amp; B</Data><Data Name="TotalTime">1001</Data><Data Name="FriendlyName">C:\Apps\A &amp; B.exe</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">Missing Delay</Data></EventData>"#.to_owned(),
        ];
        let trace = build_boot_trace(&[], &events);
        assert_eq!(trace.entries.len(), 1);
        assert_eq!(trace.entries[0].name, "A & B");
        assert_eq!(trace.entries[0].delay_ms, 1001);
        assert_eq!(trace.entries[0].impact, StartupImpact::Medium);
    }

    #[test]
    fn zero_delay_newest_event_does_not_hide_an_older_valid_event() {
        let events = vec![
            r#"<EventData><Data Name="Name">Example</Data><Data Name="TotalTime">0</Data></EventData>"#.to_owned(),
            r#"<EventData><Data Name="Name">example</Data><Data Name="TotalTime">2500</Data></EventData>"#.to_owned(),
        ];
        let trace = build_boot_trace(&[], &events);
        assert_eq!(trace.entries.len(), 1);
        assert_eq!(trace.entries[0].delay_ms, 2500);
    }

    #[test]
    fn event_log_windows_error_codes_distinguish_access_denied() {
        assert!(matches!(
            classify_win32_error(5),
            BootTraceQueryError::AccessDenied
        ));
        assert!(matches!(
            classify_win32_error(15007),
            BootTraceQueryError::Failure(_)
        ));
    }

    #[test]
    #[ignore = "只读取本机 Diagnostics-Performance 启动事件"]
    fn local_boot_trace_smoke() {
        let trace = read_boot_trace().expect("read local startup performance events");
        println!("boot trace: {trace:?}");
        assert!(trace.entries.len() <= MAX_APPLICATION_EVENTS);
        if trace.needs_admin {
            assert!(!trace.available);
        }
    }
}
