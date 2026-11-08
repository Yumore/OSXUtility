use std::collections::{HashMap, HashSet};

/// Maximum number of driver packages accepted in one export request.
pub const MAX_KUDU_DRIVER_EXPORT_COUNT: usize = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduDriverBindingState {
    /// Windows reports a Plug and Play device record using this package's published INF.
    BoundToDeviceRecord,
    /// The binding query completed and did not find a device record for this package.
    NoDeviceRecord,
    /// Windows could not provide a trustworthy binding result.
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverPackage {
    pub id: String,
    pub published_name: String,
    pub original_name: String,
    pub provider: String,
    pub class_name: String,
    pub version: String,
    pub date: String,
    pub signer: String,
    pub folder_path: String,
    pub size_bytes: u64,
    pub size_known: bool,
    pub binding_state: KuduDriverBindingState,
    pub is_current: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverScanResult {
    pub packages: Vec<KuduDriverPackage>,
    pub total_stale_size: u64,
    pub total_stale_count: usize,
    pub total_current_count: usize,
    pub enumeration_mode: KuduDriverEnumerationMode,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KuduDriverEnumerationMode {
    StructuredXml,
    LegacyTextFallback,
    #[default]
    Unknown,
}

impl KuduDriverEnumerationMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::StructuredXml => "PnPUtil 结构化 XML",
            Self::LegacyTextFallback => "旧版文本兼容模式",
            Self::Unknown => "来源未知",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduDriverProgressPhase {
    Enumerating,
    Analyzing,
    Measuring,
    CheckingUpdates,
    Downloading,
    Installing,
    Exporting,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverProgress {
    pub phase: KuduDriverProgressPhase,
    pub current: usize,
    pub total: usize,
    pub current_label: String,
    pub percent: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverUpdate {
    pub id: String,
    pub update_id: String,
    pub device_name: String,
    pub device_id: String,
    pub class_name: String,
    pub current_version: String,
    pub current_date: String,
    pub available_version: String,
    pub available_date: String,
    pub provider: String,
    pub update_title: String,
    pub download_size: String,
    pub selected: bool,
    pub is_hidden: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverUpdateScanResult {
    pub updates: Vec<KuduDriverUpdate>,
    pub ignored_updates: Vec<KuduDriverUpdate>,
    pub total_available: usize,
    pub scan_duration_ms: u64,
    pub updates_disabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverActionResult {
    pub installed: usize,
    pub removed: usize,
    pub failed: usize,
    pub reboot_required: bool,
    pub space_recovered: u64,
    pub space_recovered_complete: bool,
    pub rollback_backups: Vec<String>,
    pub errors: Vec<KuduDriverActionError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverActionError {
    pub item: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverIgnoreResult {
    pub windows_update_hidden: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverApplyRequest {
    /// Must only be set after the UI presents and the user accepts the exact changes.
    pub confirmed: bool,
    pub update_ids: Vec<String>,
    pub stale_published_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverCleanRequest {
    /// Must only be set after the user explicitly requested removal of these package names.
    pub confirmed: bool,
    pub published_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverRestoreRequest {
    /// Driver restoration can replace a currently bound driver and requires explicit consent.
    pub confirmed: bool,
    pub exported_inf_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverExportSelection {
    pub published_name: String,
    pub original_name: String,
    pub provider: String,
    pub class_name: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverExportRequest {
    /// Must only be set after the exact package list and destination are shown and accepted.
    pub confirmed: bool,
    /// Existing parent directory selected by the user.
    pub target_directory: String,
    /// Exact new child directory accepted by the user; `None` lets GUI flows choose a unique name.
    pub output_directory: Option<String>,
    pub packages: Vec<KuduDriverExportSelection>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduDriverExportItemStatus {
    Exported,
    Failed,
    SkippedChanged,
    Cancelled,
    NotAttempted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverExportItemResult {
    pub published_name: String,
    pub status: KuduDriverExportItemStatus,
    pub output_directory: String,
    pub exported_inf_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDriverExportResult {
    /// Empty when every requested package was rejected before an output directory was created.
    pub output_directory: String,
    pub items: Vec<KuduDriverExportItemResult>,
    pub cancelled: bool,
}

pub trait KuduDriverManagerProvider: Send + Sync {
    fn scan_packages(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverScanResult, String>;

    fn scan_updates(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverUpdateScanResult, String>;

    fn set_update_ignored(
        &self,
        update_id: &str,
        ignored: bool,
    ) -> Result<KuduDriverIgnoreResult, String>;

    fn list_rollback_backups(&self) -> Result<Vec<String>, String>;

    fn apply(
        &self,
        request: &KuduDriverApplyRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String>;

    fn clean_packages(
        &self,
        _request: &KuduDriverCleanRequest,
        _progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String> {
        Err("当前驱动管理器不支持按指定名称清理驱动包。".to_owned())
    }

    fn restore_exported_driver(
        &self,
        request: &KuduDriverRestoreRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String>;

    fn export_packages(
        &self,
        _request: &KuduDriverExportRequest,
        _progress: &dyn Fn(KuduDriverProgress),
        _is_cancelled: &dyn Fn() -> bool,
    ) -> Result<KuduDriverExportResult, String> {
        Err("当前驱动管理器不支持用户主动导出驱动包。".to_owned())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawKuduDriver {
    pub published_name: String,
    pub original_name: String,
    pub provider: String,
    pub class_name: String,
    pub version: String,
    pub date: String,
    pub signer: String,
}

pub fn parse_enum_drivers(stdout: &str) -> Vec<RawKuduDriver> {
    let mut drivers = Vec::new();
    for block in split_blank_blocks(stdout) {
        let mut fields = HashMap::<String, String>::new();
        for line in block.lines() {
            if let Some((key, value)) = line.split_once(':') {
                let value = value.trim();
                if !value.is_empty() {
                    fields.insert(key.trim().to_ascii_lowercase(), value.to_owned());
                }
            }
        }
        let published_name =
            first_field(&fields, &["published name", "oem inf", "published name:"]);
        if !published_name.to_ascii_lowercase().starts_with("oem") {
            continue;
        }
        let mut version = first_field(&fields, &["driver version", "version"]);
        let mut date = first_field(&fields, &["driver date", "date"]);
        if let Some(date_version) = fields.get("driver date and version") {
            let parts = date_version.split_whitespace().collect::<Vec<_>>();
            if parts.len() == 2 {
                if date.is_empty() {
                    date = parts[0].to_owned();
                }
                if version.is_empty() {
                    version = parts[1].to_owned();
                }
            }
        }
        drivers.push(RawKuduDriver {
            original_name: nonempty_or(
                first_field(&fields, &["original name", "original inf"]),
                published_name.clone(),
            ),
            provider: nonempty_or(
                first_field(
                    &fields,
                    &["driver package provider", "provider name", "provider"],
                ),
                "Unknown".to_owned(),
            ),
            class_name: nonempty_or(
                first_field(&fields, &["class name", "class", "device class"]),
                "Unknown".to_owned(),
            ),
            signer: first_field(&fields, &["signer name", "signer"]),
            published_name,
            version,
            date,
        });
    }
    drivers
}

/// Parses the machine-readable XML inventory emitted by supported PnPUtil versions.
/// The published INF name is required because it authorizes later export and cleanup
/// requests; records without a valid identity make the entire enumeration unusable.
pub fn parse_enum_drivers_xml(xml: &str) -> Result<Vec<RawKuduDriver>, String> {
    use quick_xml::events::Event;
    use quick_xml::{Reader, XmlVersion};

    const MAX_XML_BYTES: usize = 16 * 1024 * 1024;
    const MAX_DRIVER_COUNT: usize = 20_000;
    const MAX_FIELD_BYTES: usize = 1024;

    #[derive(Default)]
    struct DriverRecord {
        published_name: Option<String>,
        fields: HashMap<String, String>,
        seen_fields: HashSet<String>,
        active_field: Option<String>,
    }

    fn field_name(name: &[u8]) -> Option<&'static str> {
        match name {
            b"OriginalName" => Some("OriginalName"),
            b"ProviderName" => Some("ProviderName"),
            b"ClassName" => Some("ClassName"),
            b"DriverVersion" => Some("DriverVersion"),
            b"SignerName" => Some("SignerName"),
            _ => None,
        }
    }

    fn finish_record(record: DriverRecord) -> Result<RawKuduDriver, String> {
        let published_name = record
            .published_name
            .map(|name| name.trim().to_owned())
            .filter(|name| validate_driver_package_name(name))
            .ok_or_else(|| "PnPUtil XML 驱动记录缺少有效的 DriverName。".to_owned())?;
        let mut fields = record.fields;
        let original_name = safe_xml_field(fields.remove("OriginalName"), "OriginalName")?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| published_name.clone());
        let provider = safe_xml_field(fields.remove("ProviderName"), "ProviderName")?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Unknown".to_owned());
        let class_name = safe_xml_field(fields.remove("ClassName"), "ClassName")?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Unknown".to_owned());
        let driver_version = safe_xml_field(fields.remove("DriverVersion"), "DriverVersion")?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Unknown".to_owned());
        let signer = safe_xml_field(fields.remove("SignerName"), "SignerName")?.unwrap_or_default();
        let mut version_parts = driver_version.split_whitespace();
        let first = version_parts.next().unwrap_or_default();
        let second = version_parts.next();
        let has_extra = version_parts.next().is_some();
        let (date, version) = if !has_extra
            && second.is_some_and(|value| {
                !value.is_empty()
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || byte == b'.')
                    && value.contains('.')
            }) {
            (first.to_owned(), second.unwrap_or_default().to_owned())
        } else if first
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
            && first.contains('.')
        {
            (String::new(), first.to_owned())
        } else {
            (String::new(), driver_version)
        };
        Ok(RawKuduDriver {
            published_name,
            original_name,
            provider,
            class_name,
            version,
            date,
            signer,
        })
    }

    fn safe_xml_field(value: Option<String>, name: &str) -> Result<Option<String>, String> {
        let Some(value) = value else {
            return Ok(None);
        };
        let value = value.trim();
        if value.len() > MAX_FIELD_BYTES || value.chars().any(char::is_control) {
            return Err(format!("PnPUtil XML 字段 {name} 超出安全范围。"));
        }
        Ok(Some(value.to_owned()))
    }

    fn append_text(record: &mut DriverRecord, text: &str) -> Result<(), String> {
        let Some(field) = record.active_field.as_ref() else {
            return Ok(());
        };
        if text.chars().any(char::is_control) && !text.chars().all(char::is_whitespace) {
            return Err(format!("PnPUtil XML 字段 {field} 含控制字符。"));
        }
        let value = record.fields.entry(field.clone()).or_default();
        value.push_str(text);
        if value.len() > MAX_FIELD_BYTES {
            return Err(format!("PnPUtil XML 字段 {field} 超出安全范围。"));
        }
        Ok(())
    }

    if xml.is_empty() || xml.len() > MAX_XML_BYTES {
        return Err("PnPUtil XML 为空或超过 16 MiB 限制。".to_owned());
    }
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    let mut root_seen = false;
    let mut root_closed = false;
    let mut current_record: Option<DriverRecord> = None;
    let mut drivers = Vec::new();
    let mut published_names = HashSet::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => {
                let name = element.name();
                let name = name.as_ref();
                if depth == 0 {
                    if root_seen || root_closed || name != b"PnpUtil" {
                        return Err("PnPUtil XML 根节点无效。".to_owned());
                    }
                    root_seen = true;
                } else if root_closed {
                    return Err("PnPUtil XML 根节点后仍包含内容。".to_owned());
                } else if depth == 1 {
                    if name != b"Driver" || current_record.is_some() {
                        return Err("PnPUtil XML 包含无法识别的顶层记录。".to_owned());
                    }
                    let mut record = DriverRecord::default();
                    for attribute in element.attributes().with_checks(true) {
                        let attribute =
                            attribute.map_err(|_| "PnPUtil XML Driver 属性无效。".to_owned())?;
                        if attribute.key.as_ref() == b"DriverName" {
                            if record.published_name.is_some() {
                                return Err("PnPUtil XML DriverName 重复。".to_owned());
                            }
                            record.published_name = Some(
                                attribute
                                    .decoded_and_normalized_value(
                                        XmlVersion::Explicit1_0,
                                        reader.decoder(),
                                    )
                                    .map_err(|_| "PnPUtil XML DriverName 无法解码。".to_owned())?
                                    .into_owned(),
                            );
                        }
                    }
                    current_record = Some(record);
                } else if let Some(record) = current_record.as_mut() {
                    if depth == 2 {
                        record.active_field = field_name(name).map(str::to_owned);
                        if let Some(field) = record.active_field.as_ref() {
                            if !record.seen_fields.insert(field.clone()) {
                                return Err(format!("PnPUtil XML 字段 {field} 重复。"));
                            }
                        }
                    } else if record.active_field.is_some() {
                        return Err("PnPUtil XML 标量字段包含嵌套元素。".to_owned());
                    }
                }
                depth = depth.saturating_add(1);
            }
            Ok(Event::Empty(element)) => {
                let name = element.name();
                let name = name.as_ref();
                if root_closed {
                    return Err("PnPUtil XML 根节点后仍包含内容。".to_owned());
                } else if depth == 0 && name == b"PnpUtil" {
                    if root_seen || root_closed {
                        return Err("PnPUtil XML 根节点无效。".to_owned());
                    }
                    root_seen = true;
                    root_closed = true;
                } else if depth == 1 && name == b"Driver" {
                    let mut record = DriverRecord::default();
                    for attribute in element.attributes().with_checks(true) {
                        let attribute =
                            attribute.map_err(|_| "PnPUtil XML Driver 属性无效。".to_owned())?;
                        if attribute.key.as_ref() == b"DriverName" {
                            if record.published_name.is_some() {
                                return Err("PnPUtil XML DriverName 重复。".to_owned());
                            }
                            record.published_name = Some(
                                attribute
                                    .decoded_and_normalized_value(
                                        XmlVersion::Explicit1_0,
                                        reader.decoder(),
                                    )
                                    .map_err(|_| "PnPUtil XML DriverName 无法解码。".to_owned())?
                                    .into_owned(),
                            );
                        }
                    }
                    let driver = finish_record(record)?;
                    if !published_names.insert(driver.published_name.to_ascii_lowercase()) {
                        return Err("PnPUtil XML 包含重复的 DriverName。".to_owned());
                    }
                    drivers.push(driver);
                    if drivers.len() > MAX_DRIVER_COUNT {
                        return Err(format!("驱动包数量超过安全上限 {MAX_DRIVER_COUNT}。"));
                    }
                } else if depth == 1 {
                    return Err("PnPUtil XML 包含无法识别的顶层记录。".to_owned());
                } else if depth == 2 {
                    if let (Some(record), Some(field)) = (current_record.as_mut(), field_name(name))
                    {
                        if !record.seen_fields.insert(field.to_owned()) {
                            return Err(format!("PnPUtil XML 字段 {field} 重复。"));
                        }
                        record.fields.insert(field.to_owned(), String::new());
                    }
                }
            }
            Ok(Event::Text(text)) => {
                let decoded = text
                    .decode()
                    .map_err(|_| "PnPUtil XML 文本无法解码。".to_owned())?;
                if let Some(record) = current_record.as_mut() {
                    if record.active_field.is_some() {
                        let unescaped = quick_xml::escape::unescape(&decoded)
                            .map_err(|_| "PnPUtil XML 文本转义无效。".to_owned())?;
                        append_text(record, &unescaped)?;
                    } else if depth <= 2 && !decoded.trim().is_empty() {
                        return Err("PnPUtil XML Driver 记录包含未识别文本。".to_owned());
                    }
                } else if !decoded.trim().is_empty() {
                    return Err("PnPUtil XML 根节点包含未归属记录的文本。".to_owned());
                }
            }
            Ok(Event::CData(text)) => {
                let decoded = text
                    .decode()
                    .map_err(|_| "PnPUtil XML 文本无法解码。".to_owned())?;
                if let Some(record) = current_record.as_mut() {
                    if record.active_field.is_some() {
                        append_text(record, &decoded)?;
                    } else if depth <= 2 && !decoded.trim().is_empty() {
                        return Err("PnPUtil XML Driver 记录包含未识别文本。".to_owned());
                    }
                } else if !decoded.trim().is_empty() {
                    return Err("PnPUtil XML 根节点包含未归属记录的文本。".to_owned());
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                let Some(record) = current_record.as_mut() else {
                    return Err("PnPUtil XML 根节点含未归属实体引用。".to_owned());
                };
                if record.active_field.is_none() {
                    return Err("PnPUtil XML 未识别字段含实体引用。".to_owned());
                }
                let reference_name = reference
                    .decode()
                    .map_err(|_| "PnPUtil XML 实体引用无法解码。".to_owned())?;
                let character = match reference_name.as_ref() {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "apos" => '\'',
                    "quot" => '"',
                    _ => reference
                        .resolve_char_ref()
                        .map_err(|_| "PnPUtil XML 字符引用无效。".to_owned())?
                        .ok_or_else(|| "PnPUtil XML 不允许自定义实体。".to_owned())?,
                };
                append_text(record, &character.to_string())?;
            }
            Ok(Event::End(element)) => {
                let name = element.name();
                let name = name.as_ref();
                depth = depth.saturating_sub(1);
                if name == b"PnpUtil" {
                    if depth != 0 || current_record.is_some() {
                        return Err("PnPUtil XML 根节点结构无效。".to_owned());
                    }
                    root_closed = true;
                } else if name == b"Driver" {
                    if depth != 1 {
                        return Err("PnPUtil XML Driver 记录结构无效。".to_owned());
                    }
                    let record = current_record
                        .take()
                        .ok_or_else(|| "PnPUtil XML Driver 记录不匹配。".to_owned())?;
                    let driver = finish_record(record)?;
                    if !published_names.insert(driver.published_name.to_ascii_lowercase()) {
                        return Err("PnPUtil XML 包含重复的 DriverName。".to_owned());
                    }
                    drivers.push(driver);
                    if drivers.len() > MAX_DRIVER_COUNT {
                        return Err(format!("驱动包数量超过安全上限 {MAX_DRIVER_COUNT}。"));
                    }
                } else if let Some(record) = current_record.as_mut() {
                    if record.active_field.as_deref() == field_name(name) {
                        record.active_field = None;
                    }
                }
            }
            Ok(Event::DocType(_)) => {
                return Err("PnPUtil XML 不允许包含 DTD。".to_owned());
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err("PnPUtil XML 格式无效或不完整。".to_owned()),
        }
        buffer.clear();
    }
    if !root_seen || !root_closed || depth != 0 || current_record.is_some() {
        return Err("PnPUtil XML 清单不完整。".to_owned());
    }
    Ok(drivers)
}

fn split_blank_blocks(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut start = 0;
    let mut previous_blank = true;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let blank = line.trim().is_empty();
        if blank && !previous_blank {
            let end = offset + line.len();
            if end > start {
                blocks.push(&text[start..end]);
            }
            start = end;
        }
        previous_blank = blank;
        offset += line.len();
    }
    if start < text.len() {
        blocks.push(&text[start..]);
    }
    blocks
}

fn first_field(fields: &HashMap<String, String>, names: &[&str]) -> String {
    names
        .iter()
        .find_map(|name| fields.get(*name))
        .cloned()
        .unwrap_or_default()
}

fn nonempty_or(value: String, fallback: String) -> String {
    if value.is_empty() {
        fallback
    } else {
        value
    }
}

pub fn driver_identity_key(driver: &RawKuduDriver) -> String {
    let published = driver.published_name.trim().to_ascii_lowercase();
    let original = driver.original_name.trim().to_ascii_lowercase();
    let provider = driver.provider.trim().to_ascii_lowercase();
    let has_original = original.ends_with(".inf") && original != published;
    let has_provider = !provider.is_empty() && provider != "unknown";
    if has_original && has_provider {
        format!("inf:{original}|{provider}")
    } else {
        format!("pkg:{published}")
    }
}

pub fn find_superseded_drivers(
    raw_drivers: &[RawKuduDriver],
    active_names: &HashSet<String>,
) -> HashSet<String> {
    let mut groups = HashMap::<String, Vec<&RawKuduDriver>>::new();
    for driver in raw_drivers {
        groups
            .entry(driver_identity_key(driver))
            .or_default()
            .push(driver);
    }
    let mut superseded = HashSet::new();
    for group in groups.values().filter(|group| group.len() > 1) {
        let anchor = group
            .iter()
            .filter(|driver| {
                active_names.contains(&driver.published_name.to_ascii_lowercase())
                    && is_comparable_version(&driver.version)
            })
            .max_by(|left, right| compare_versions(&left.version, &right.version));
        let Some(anchor) = anchor else { continue };
        for driver in group {
            if active_names.contains(&driver.published_name.to_ascii_lowercase())
                || !is_comparable_version(&driver.version)
            {
                continue;
            }
            if compare_versions(&anchor.version, &driver.version) == std::cmp::Ordering::Greater {
                superseded.insert(driver.published_name.to_ascii_lowercase());
            }
        }
    }
    superseded
}

fn is_comparable_version(version: &str) -> bool {
    !version.is_empty()
        && version.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && part.parse::<u64>().is_ok()
        })
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left = left
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect::<Vec<_>>();
    let right = right
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect::<Vec<_>>();
    for index in 0..left.len().max(right.len()) {
        match left
            .get(index)
            .copied()
            .unwrap_or(0)
            .cmp(&right.get(index).copied().unwrap_or(0))
        {
            std::cmp::Ordering::Equal => {}
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

pub fn partition_ignored_updates(
    found: Vec<KuduDriverUpdate>,
    ignored_ids: &[String],
) -> (Vec<KuduDriverUpdate>, Vec<KuduDriverUpdate>) {
    let ignored = ignored_ids
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let mut offered = Vec::new();
    let mut ignored_updates = Vec::new();
    for update in found {
        if update.is_hidden
            || (!update.update_id.is_empty() && ignored.contains(update.update_id.as_str()))
        {
            let mut update = update;
            update.selected = false;
            ignored_updates.push(update);
        } else {
            offered.push(update);
        }
    }
    (offered, ignored_updates)
}

pub fn set_ignored_update_id(
    ignored_ids: &[String],
    update_id: &str,
    ignored: bool,
) -> Vec<String> {
    let mut next = Vec::new();
    for existing in ignored_ids {
        if !next.contains(existing) {
            next.push(existing.clone());
        }
    }
    if ignored {
        if !next.iter().any(|existing| existing == update_id) {
            next.push(update_id.to_owned());
        }
    } else {
        next.retain(|existing| existing != update_id);
    }
    if next.len() > 500 {
        next.drain(..next.len() - 500);
    }
    next
}

pub fn validate_driver_package_name(name: &str) -> bool {
    if name.len() > 32 {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let Some(number) = lower
        .strip_prefix("oem")
        .and_then(|value| value.strip_suffix(".inf"))
    else {
        return false;
    };
    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn validate_windows_update_id(id: &str) -> bool {
    let parts = id.split('-').collect::<Vec<_>>();
    parts.len() == 5
        && [8, 4, 4, 4, 12].iter().zip(parts).all(|(length, part)| {
            part.len() == *length && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

#[cfg(test)]
mod tests {
    use super::{
        find_superseded_drivers, parse_enum_drivers, partition_ignored_updates,
        validate_driver_package_name, validate_windows_update_id, KuduDriverUpdate, RawKuduDriver,
    };
    use std::collections::HashSet;

    fn driver(published_name: &str, version: &str) -> RawKuduDriver {
        RawKuduDriver {
            published_name: published_name.to_owned(),
            original_name: "sample.inf".to_owned(),
            provider: "Sample Vendor".to_owned(),
            class_name: "Net".to_owned(),
            version: version.to_owned(),
            date: String::new(),
            signer: String::new(),
        }
    }

    #[test]
    fn parses_modern_combined_driver_date_version_field() {
        let parsed = parse_enum_drivers(
            "Published Name : oem42.inf\nOriginal Name : sample.inf\nDriver Date and Version : 07/18/1968 10.1.45.9\nDriver Package Provider : Sample\nClass Name : Net\n",
        );
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].version, "10.1.45.9");
        assert_eq!(parsed[0].date, "07/18/1968");
    }

    #[test]
    fn stale_package_requires_same_inf_provider_and_newer_active_anchor() {
        let rows = vec![driver("oem1.inf", "1.2.0.0"), driver("oem2.inf", "1.1.9.0")];
        let active = HashSet::from(["oem1.inf".to_owned()]);
        assert_eq!(
            find_superseded_drivers(&rows, &active),
            HashSet::from(["oem2.inf".to_owned()])
        );
    }

    #[test]
    fn unknown_versions_and_unbound_groups_are_never_stale() {
        let rows = vec![driver("oem1.inf", "unknown"), driver("oem2.inf", "1.0")];
        assert!(find_superseded_drivers(&rows, &HashSet::from(["oem1.inf".to_owned()])).is_empty());
        assert!(find_superseded_drivers(&rows, &HashSet::new()).is_empty());
        let overflowing = vec![
            driver("oem1.inf", "18446744073709551616.0"),
            driver("oem2.inf", "1.0"),
        ];
        assert!(
            find_superseded_drivers(&overflowing, &HashSet::from(["oem1.inf".to_owned()]))
                .is_empty()
        );
    }

    #[test]
    fn update_ignore_is_deselected_and_package_ids_are_strict() {
        let update = KuduDriverUpdate {
            id: "row".to_owned(),
            update_id: "a".to_owned(),
            device_name: String::new(),
            device_id: String::new(),
            class_name: String::new(),
            current_version: String::new(),
            current_date: String::new(),
            available_version: String::new(),
            available_date: String::new(),
            provider: String::new(),
            update_title: String::new(),
            download_size: String::new(),
            selected: true,
            is_hidden: false,
        };
        let (offered, ignored) = partition_ignored_updates(vec![update], &["a".to_owned()]);
        assert!(offered.is_empty());
        assert!(!ignored[0].selected);
        assert!(validate_driver_package_name("oem123.inf"));
        assert!(!validate_driver_package_name("oem123.inf /force"));
        assert!(validate_windows_update_id(
            "01234567-89ab-cdef-0123-456789abcdef"
        ));
        assert!(!validate_windows_update_id("not-an-update"));
    }

    #[test]
    fn ignored_update_ids_remain_ordered_and_unique() {
        let initial = vec!["first".to_owned(), "second".to_owned()];
        let updated = super::set_ignored_update_id(&initial, "third", true);
        assert_eq!(updated, ["first", "second", "third"]);
        assert_eq!(
            super::set_ignored_update_id(&updated, "third", true),
            updated
        );
        assert_eq!(
            super::set_ignored_update_id(&updated, "second", false),
            ["first", "third"]
        );
    }
}
