use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::EventLog::{
    EvtClose, EvtFormatMessage, EvtFormatMessageEvent, EvtNext, EvtOpenPublisherMetadata, EvtQuery,
    EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml, EVT_HANDLE,
};

const EVENT_CHANNEL: &str = "Microsoft-Windows-Defrag/Operational";
const EVENT_PUBLISHER: &str = "Microsoft-Windows-Defrag";
const MAX_EVENTS: usize = 200;
const MAX_EVENT_XML_BYTES: u32 = 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 64 * 1024;
const EVENT_SCAN_BUDGET: Duration = Duration::from_secs(15);
const EVENT_WAIT_MS: u32 = 1_000;

pub(super) fn collect_recent_trim_events() -> Result<Vec<(String, String)>, String> {
    let channel = wide(EVENT_CHANNEL);
    let query = unsafe {
        EvtQuery(
            EVT_HANDLE(0),
            PCWSTR::from_raw(channel.as_ptr()),
            PCWSTR::null(),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }
    .map_err(|error| format!("读取 Defrag Operational 事件通道失败：{error}"))?;
    let query = EventLogHandle(query);
    let publisher = open_publisher_metadata();
    let started = Instant::now();
    let mut result = Vec::new();
    let mut scanned = 0usize;

    while scanned < MAX_EVENTS {
        if started.elapsed() >= EVENT_SCAN_BUDGET {
            return Err("读取 Defrag Operational 事件超过 15 秒。".to_owned());
        }
        let mut raw_events = [0isize; 1];
        let mut returned = 0u32;
        let succeeded =
            unsafe { EvtNext(query.0, &mut raw_events, EVENT_WAIT_MS, 0, &mut returned) };
        if !succeeded.as_bool() {
            let error = unsafe { GetLastError() };
            if error == ERROR_NO_MORE_ITEMS {
                break;
            }
            if error.0 == 1460 {
                continue;
            }
            return Err(format!(
                "枚举 Defrag Operational 事件失败（Win32 {}）。",
                error.0
            ));
        }
        if returned != 1 || raw_events[0] == 0 {
            return Err("Defrag Operational 事件返回了异常的对象数量。".to_owned());
        }
        scanned += 1;
        let event = EventLogHandle(EVT_HANDLE(raw_events[0]));
        let Ok(xml) = render_event_xml(event.0) else {
            continue;
        };
        if event_id(&xml) != Some(258) {
            continue;
        }
        let Some(when) = event_system_time(&xml) else {
            continue;
        };
        let message = publisher
            .as_ref()
            .and_then(|publisher| format_event_message(publisher.0, event.0))
            .unwrap_or_default();
        result.push((when, message));
    }
    Ok(result)
}

fn open_publisher_metadata() -> Option<EventLogHandle> {
    let publisher = wide(EVENT_PUBLISHER);
    unsafe {
        EvtOpenPublisherMetadata(
            EVT_HANDLE(0),
            PCWSTR::from_raw(publisher.as_ptr()),
            PCWSTR::null(),
            0,
            0,
        )
    }
    .ok()
    .map(EventLogHandle)
}

fn format_event_message(publisher: EVT_HANDLE, event: EVT_HANDLE) -> Option<String> {
    let mut buffer_used = 0u32;
    let first = unsafe {
        EvtFormatMessage(
            publisher,
            event,
            0,
            None,
            EvtFormatMessageEvent.0,
            None,
            &mut buffer_used,
        )
    };
    if first.as_bool() {
        return None;
    }
    if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER
        || buffer_used == 0
        || buffer_used as usize > MAX_MESSAGE_CHARS
    {
        return None;
    }
    let mut buffer = vec![0u16; buffer_used as usize];
    let formatted = unsafe {
        EvtFormatMessage(
            publisher,
            event,
            0,
            None,
            EvtFormatMessageEvent.0,
            Some(&mut buffer),
            &mut buffer_used,
        )
    };
    if !formatted.as_bool() {
        return None;
    }
    let units = (buffer_used as usize).min(buffer.len());
    let message = String::from_utf16_lossy(&buffer[..units]);
    Some(message.trim_end_matches('\0').to_owned())
}

fn render_event_xml(event: EVT_HANDLE) -> Result<String, String> {
    let mut buffer_bytes = 0u32;
    let mut property_count = 0u32;
    let first = unsafe {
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
    if first.as_bool() || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return Err("无法读取 Defrag Operational 事件 XML 大小。".to_owned());
    }
    if buffer_bytes == 0 || buffer_bytes > MAX_EVENT_XML_BYTES {
        return Err("Defrag Operational 事件 XML 超过 1 MiB 限制。".to_owned());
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
        return Err(format!(
            "读取 Defrag Operational 事件 XML 失败（Win32 {}）。",
            unsafe { GetLastError() }.0
        ));
    }
    let units = (buffer_bytes as usize / 2).min(buffer.len());
    Ok(String::from_utf16_lossy(&buffer[..units])
        .trim_end_matches('\0')
        .to_owned())
}

fn event_id(xml: &str) -> Option<u32> {
    let tag = xml.find("<EventID")?;
    let content_start = xml[tag..].find('>')? + tag + 1;
    let content_end = xml[content_start..].find("</EventID>")? + content_start;
    xml[content_start..content_end].trim().parse().ok()
}

fn event_system_time(xml: &str) -> Option<String> {
    let start = xml.find("<TimeCreated")?;
    let end = xml[start..].find('>')? + start;
    let attributes = &xml[start..end];
    let prefix = "SystemTime=\"";
    let value_start = attributes.find(prefix)? + prefix.len();
    let value_end = attributes[value_start..].find('"')? + value_start;
    Some(attributes[value_start..value_end].to_owned())
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

struct EventLogHandle(EVT_HANDLE);

impl Drop for EventLogHandle {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}
