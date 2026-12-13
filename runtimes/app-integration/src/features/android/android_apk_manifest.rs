use app_core::error::AppError;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;
const RES_XML_TYPE: u16 = 0x0003;
const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const UTF8_FLAG: u32 = 1 << 8;
const NO_INDEX: u32 = u32::MAX;
const TYPE_STRING: u8 = 0x03;
const ANDROID_NAMESPACE: &str = "http://schemas.android.com/apk/res/android";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AndroidApkManifestIdentity {
    pub package_name: String,
    pub version_name: String,
}

/// Reads package and version identity from an APK's compiled AndroidManifest.xml.
pub(crate) fn read_identity(apk_path: &Path) -> Result<AndroidApkManifestIdentity, AppError> {
    let archive_file = File::open(apk_path)
        .map_err(|error| AppError::new(format!("打开 Android APK 失败：{error}")))?;
    let mut archive = ZipArchive::new(archive_file)
        .map_err(|error| AppError::new(format!("读取 Android APK 归档失败：{error}")))?;
    if archive
        .file_names()
        .filter(|name| *name == "AndroidManifest.xml")
        .count()
        != 1
    {
        return Err(AppError::new(
            "Android APK 必须包含唯一的 AndroidManifest.xml。",
        ));
    }
    let mut manifest = archive
        .by_name("AndroidManifest.xml")
        .map_err(|error| AppError::new(format!("Android APK 缺少有效的应用清单：{error}")))?;
    let declared_size = manifest.size();
    if declared_size == 0 || declared_size > MAX_MANIFEST_BYTES {
        return Err(AppError::new("Android APK 应用清单大小无效。"));
    }
    let mut bytes = Vec::with_capacity(declared_size as usize);
    manifest
        .by_ref()
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::new(format!("读取 Android APK 应用清单失败：{error}")))?;
    if bytes.len() as u64 != declared_size {
        return Err(AppError::new("Android APK 应用清单读取不完整。"));
    }
    parse_identity(&bytes).map_err(AppError::new)
}

fn parse_identity(bytes: &[u8]) -> Result<AndroidApkManifestIdentity, String> {
    let (xml_type, xml_header_size, xml_size) = chunk_header(bytes, 0)?;
    if xml_type != RES_XML_TYPE || xml_header_size < 8 || xml_size != bytes.len() {
        return Err("Android APK 应用清单二进制格式无效。".to_owned());
    }

    let mut cursor = xml_header_size;
    let mut strings = None;
    while cursor < xml_size {
        let (chunk_type, header_size, chunk_size) = chunk_header(bytes, cursor)?;
        let chunk_end = cursor
            .checked_add(chunk_size)
            .ok_or_else(|| "Android APK 应用清单区块长度溢出。".to_owned())?;
        if header_size < 8 || chunk_size < header_size || chunk_end > xml_size {
            return Err("Android APK 应用清单区块边界无效。".to_owned());
        }
        match chunk_type {
            RES_STRING_POOL_TYPE => {
                if strings.is_some() {
                    return Err("Android APK 应用清单包含重复字符串表。".to_owned());
                }
                strings = Some(parse_string_pool(bytes, cursor, header_size, chunk_size)?);
            }
            RES_XML_START_ELEMENT_TYPE => {
                let strings = strings
                    .as_ref()
                    .ok_or_else(|| "Android APK 应用清单缺少字符串表。".to_owned())?;
                return parse_manifest_element(bytes, cursor, header_size, chunk_size, strings);
            }
            _ => {}
        }
        cursor = chunk_end;
    }
    Err("Android APK 应用清单缺少根元素。".to_owned())
}

fn parse_string_pool(
    bytes: &[u8],
    offset: usize,
    header_size: usize,
    chunk_size: usize,
) -> Result<Vec<String>, String> {
    const MIN_STRING_POOL_HEADER: usize = 28;
    if header_size < MIN_STRING_POOL_HEADER {
        return Err("Android APK 字符串表头无效。".to_owned());
    }
    let end = offset
        .checked_add(chunk_size)
        .ok_or_else(|| "Android APK 字符串表偏移溢出。".to_owned())?;
    let count = read_u32(bytes, offset + 8)? as usize;
    let style_count = read_u32(bytes, offset + 12)? as usize;
    let flags = read_u32(bytes, offset + 16)?;
    let strings_start = read_u32(bytes, offset + 20)? as usize;
    let styles_start = read_u32(bytes, offset + 24)? as usize;
    let offsets_size = count
        .checked_add(style_count)
        .and_then(|entries| entries.checked_mul(4))
        .ok_or_else(|| "Android APK 字符串表长度溢出。".to_owned())?;
    let offsets_start = offset
        .checked_add(header_size)
        .ok_or_else(|| "Android APK 字符串表偏移溢出。".to_owned())?;
    let offsets_end = offsets_start
        .checked_add(offsets_size)
        .ok_or_else(|| "Android APK 字符串表长度溢出。".to_owned())?;
    let minimum_strings_start = header_size
        .checked_add(offsets_size)
        .ok_or_else(|| "Android APK 字符串表长度溢出。".to_owned())?;
    let strings_end = if styles_start == 0 {
        end
    } else {
        if style_count == 0 || styles_start <= strings_start || styles_start > chunk_size {
            return Err("Android APK 样式表边界无效。".to_owned());
        }
        offset
            .checked_add(styles_start)
            .ok_or_else(|| "Android APK 样式表偏移溢出。".to_owned())?
    };
    if count > 65_536
        || offsets_end > end
        || strings_start < minimum_strings_start
        || strings_end > end
        || (style_count > 0 && styles_start == 0)
        || offset
            .checked_add(strings_start)
            .is_none_or(|start| start > strings_end)
    {
        return Err("Android APK 字符串表边界无效。".to_owned());
    }

    let mut strings = Vec::with_capacity(count);
    for index in 0..count {
        let string_offset = read_u32(bytes, offsets_start + index * 4)? as usize;
        let start = offset
            .checked_add(strings_start)
            .and_then(|start| start.checked_add(string_offset))
            .ok_or_else(|| "Android APK 字符串偏移溢出。".to_owned())?;
        if start >= strings_end {
            return Err("Android APK 字符串偏移超出范围。".to_owned());
        }
        let value = if flags & UTF8_FLAG != 0 {
            read_utf8_string(bytes, start, strings_end)?
        } else {
            read_utf16_string(bytes, start, strings_end)?
        };
        strings.push(value);
    }
    Ok(strings)
}

fn parse_manifest_element(
    bytes: &[u8],
    offset: usize,
    header_size: usize,
    chunk_size: usize,
    strings: &[String],
) -> Result<AndroidApkManifestIdentity, String> {
    const XML_NODE_HEADER_SIZE: usize = 16;
    const ATTRIBUTE_EXTENSION_SIZE: usize = 20;
    const ATTRIBUTE_SIZE: usize = 20;
    if header_size < XML_NODE_HEADER_SIZE || header_size + ATTRIBUTE_EXTENSION_SIZE > chunk_size {
        return Err("Android APK 根元素结构无效。".to_owned());
    }
    let extension = offset + header_size;
    let element_name = string_at(strings, read_u32(bytes, extension + 4)?)?;
    if element_name != "manifest" {
        return Err("Android APK 应用清单根元素不是 manifest。".to_owned());
    }
    let attribute_start = read_u16(bytes, extension + 8)? as usize;
    let attribute_size = read_u16(bytes, extension + 10)? as usize;
    let attribute_count = read_u16(bytes, extension + 12)? as usize;
    if attribute_start < ATTRIBUTE_EXTENSION_SIZE || attribute_size < ATTRIBUTE_SIZE {
        return Err("Android APK 根元素属性结构无效。".to_owned());
    }
    let attributes = extension
        .checked_add(attribute_start)
        .ok_or_else(|| "Android APK 根元素属性偏移溢出。".to_owned())?;
    let attributes_end = attributes
        .checked_add(
            attribute_size
                .checked_mul(attribute_count)
                .ok_or_else(|| "Android APK 根元素属性数量溢出。".to_owned())?,
        )
        .ok_or_else(|| "Android APK 根元素属性偏移溢出。".to_owned())?;
    let chunk_end = offset
        .checked_add(chunk_size)
        .ok_or_else(|| "Android APK 根元素长度溢出。".to_owned())?;
    if attributes_end > chunk_end {
        return Err("Android APK 根元素属性超出区块范围。".to_owned());
    }

    let mut package_name = None;
    let mut version_name = None;
    for index in 0..attribute_count {
        let attribute = attributes + index * attribute_size;
        let namespace = read_u32(bytes, attribute)?;
        let name = string_at(strings, read_u32(bytes, attribute + 4)?)?;
        if namespace == NO_INDEX && name == "package" {
            if package_name.is_some() {
                return Err("Android APK 根元素包含重复 package 属性。".to_owned());
            }
            package_name = Some(read_attribute_string(bytes, attribute, strings)?.to_owned());
        }
        if name == "versionName"
            && namespace != NO_INDEX
            && string_at(strings, namespace)? == ANDROID_NAMESPACE
        {
            if version_name.is_some() {
                return Err("Android APK 根元素包含重复 versionName 属性。".to_owned());
            }
            version_name = Some(read_attribute_string(bytes, attribute, strings)?.to_owned());
        }
    }
    Ok(AndroidApkManifestIdentity {
        package_name: package_name
            .ok_or_else(|| "Android APK 应用清单没有 package 属性。".to_owned())?,
        version_name: version_name
            .ok_or_else(|| "Android APK 应用清单没有 versionName 属性。".to_owned())?,
    })
}

fn read_attribute_string(
    bytes: &[u8],
    attribute: usize,
    strings: &[String],
) -> Result<String, String> {
    let raw_value = read_u32(bytes, attribute + 8)?;
    if raw_value != NO_INDEX {
        return Ok(string_at(strings, raw_value)?.to_owned());
    }
    let typed_value = attribute + 12;
    if read_u16(bytes, typed_value)? < 8 || bytes.get(typed_value + 3) != Some(&TYPE_STRING) {
        return Err("Android APK 应用属性不是字符串。".to_owned());
    }
    Ok(string_at(strings, read_u32(bytes, typed_value + 4)?)?.to_owned())
}

fn read_utf8_string(bytes: &[u8], start: usize, end: usize) -> Result<String, String> {
    let (utf16_length, after_utf16_length) = read_length8(bytes, start, end)?;
    let (byte_length, after_byte_length) = read_length8(bytes, after_utf16_length, end)?;
    let string_end = after_byte_length
        .checked_add(byte_length)
        .ok_or_else(|| "Android APK 字符串长度溢出。".to_owned())?;
    if string_end >= end || bytes[string_end] != 0 {
        return Err("Android APK UTF-8 字符串边界无效。".to_owned());
    }
    let value = std::str::from_utf8(&bytes[after_byte_length..string_end])
        .map_err(|_| "Android APK 字符串编码无效。".to_owned())?;
    if value.encode_utf16().count() != utf16_length {
        return Err("Android APK UTF-8 字符串长度不匹配。".to_owned());
    }
    Ok(value.to_owned())
}

fn read_utf16_string(bytes: &[u8], start: usize, end: usize) -> Result<String, String> {
    let (length, content_start) = read_length16(bytes, start, end)?;
    let byte_length = length
        .checked_mul(2)
        .ok_or_else(|| "Android APK UTF-16 字符串长度溢出。".to_owned())?;
    let string_end = content_start
        .checked_add(byte_length)
        .ok_or_else(|| "Android APK UTF-16 字符串偏移溢出。".to_owned())?;
    let terminator_end = string_end
        .checked_add(2)
        .ok_or_else(|| "Android APK UTF-16 字符串偏移溢出。".to_owned())?;
    if terminator_end > end || read_u16(bytes, string_end)? != 0 {
        return Err("Android APK UTF-16 字符串边界无效。".to_owned());
    }
    let units = bytes[content_start..string_end]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    String::from_utf16(&units.collect::<Vec<_>>())
        .map_err(|_| "Android APK UTF-16 字符串编码无效。".to_owned())
}

fn read_length8(bytes: &[u8], offset: usize, end: usize) -> Result<(usize, usize), String> {
    let first = *bytes
        .get(offset)
        .filter(|_| offset < end)
        .ok_or_else(|| "Android APK 字符串长度字段缺失。".to_owned())?;
    if first & 0x80 == 0 {
        Ok((first as usize, offset + 1))
    } else {
        let second = *bytes
            .get(offset + 1)
            .filter(|_| offset + 1 < end)
            .ok_or_else(|| "Android APK 字符串长度字段被截断。".to_owned())?;
        Ok((((first as usize & 0x7f) << 8) | second as usize, offset + 2))
    }
}

fn read_length16(bytes: &[u8], offset: usize, end: usize) -> Result<(usize, usize), String> {
    if offset.checked_add(2).is_none_or(|next| next > end) {
        return Err("Android APK 字符串长度字段被截断。".to_owned());
    }
    let first = read_u16(bytes, offset)?;
    if first & 0x8000 == 0 {
        Ok((first as usize, offset + 2))
    } else {
        if offset.checked_add(4).is_none_or(|next| next > end) {
            return Err("Android APK 字符串长度字段被截断。".to_owned());
        }
        let second = read_u16(bytes, offset + 2)?;
        Ok((
            ((first as usize & 0x7fff) << 16) | second as usize,
            offset + 4,
        ))
    }
}

fn string_at(strings: &[String], index: u32) -> Result<&str, String> {
    strings
        .get(index as usize)
        .map(String::as_str)
        .ok_or_else(|| "Android APK 应用清单引用了无效字符串。".to_owned())
}

fn chunk_header(bytes: &[u8], offset: usize) -> Result<(u16, usize, usize), String> {
    let chunk_type = read_u16(bytes, offset)?;
    let header_size = read_u16(bytes, offset + 2)? as usize;
    let chunk_size = read_u32(bytes, offset + 4)? as usize;
    if header_size < 8 || chunk_size < header_size {
        return Err("Android APK 应用清单区块头无效。".to_owned());
    }
    Ok((chunk_type, header_size, chunk_size))
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let value = bytes
        .get(offset..offset.saturating_add(2))
        .ok_or_else(|| "Android APK 应用清单数据被截断。".to_owned())?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let value = bytes
        .get(offset..offset.saturating_add(4))
        .ok_or_else(|| "Android APK 应用清单数据被截断。".to_owned())?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}
