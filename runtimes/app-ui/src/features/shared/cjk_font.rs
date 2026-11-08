use eframe::egui::{Context, FontData, FontDefinitions};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

const FONT_CONFIG_PATH: &str = "configs/MapleMono.json";
const FONT_PREFERENCES_PATH: &str = "AntiDefender/ui-preferences.json";
const MAX_FONT_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FONT_CATALOG_ITEMS: usize = 512;
const MAX_FONT_DIRECTORY_DEPTH: usize = 32;
const SYSTEM_UI_FONT_ID: &str = "anti_defender_system_ui";
const SYSTEM_CJK_FONT_ID: &str = "anti_defender_system_cjk";
const SELECTED_FONT_ID: &str = "anti_defender_selected_font";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FontSelection {
    System,
    Runtime(String),
}

#[derive(Clone, Debug)]
pub(crate) struct RuntimeFont {
    pub relative_path: String,
}

pub(crate) fn install_default_font(context: &Context) {
    let selected = load_selection()
        .ok()
        .flatten()
        .or_else(|| configured_default_selection().ok())
        .unwrap_or(FontSelection::System);
    if apply_selection(context, &selected).is_err() {
        let _ = apply_selection(context, &FontSelection::System);
    }
}

pub(crate) fn configured_default_selection() -> Result<FontSelection, String> {
    let root = application_root()?;
    let config: Value = serde_json::from_slice(
        &fs::read(root.join(FONT_CONFIG_PATH))
            .map_err(|error| format!("无法读取字体库配置：{error}"))?,
    )
    .map_err(|error| format!("字体库配置格式错误：{error}"))?;
    match config
        .pointer("/runtime/default_font_source")
        .and_then(Value::as_str)
        .unwrap_or("system")
    {
        "system" => Ok(FontSelection::System),
        _ => Err("字体库默认来源配置不受支持。".to_owned()),
    }
}

pub(crate) fn scan_runtime_fonts() -> Result<Vec<RuntimeFont>, String> {
    let (font_root, supported_extensions) = font_library_root()?;
    let canonical_root = fs::canonicalize(&font_root)
        .map_err(|error| format!("无法读取字体库目录：{error}"))?;
    let mut fonts = Vec::new();
    let mut visited_directories = HashSet::new();
    collect_fonts(
        &canonical_root,
        &canonical_root,
        &supported_extensions,
        0,
        &mut visited_directories,
        &mut fonts,
    )?;
    fonts.sort_by_key(|font| font.relative_path.to_lowercase());
    Ok(fonts)
}

pub(crate) fn load_selection() -> Result<Option<FontSelection>, String> {
    let path = preferences_path()?;
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("无法读取界面字体设置：{error}")),
    };
    let preferences: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("界面字体设置格式错误：{error}"))?;
    let font = preferences.get("font");
    let source = font
        .and_then(|font| font.get("source"))
        .and_then(Value::as_str)
        .unwrap_or("system");
    match source {
        "system" => Ok(Some(FontSelection::System)),
        "runtime" => {
            let relative_path = font
                .and_then(|font| font.get("path"))
                .and_then(Value::as_str)
                .ok_or_else(|| "界面字体设置缺少字体相对路径。".to_owned())?;
            safe_relative_path(relative_path)
                .map(|path| {
                    Some(FontSelection::Runtime(path_to_config_string(&path)))
                })
                .ok_or_else(|| "界面字体设置包含无效路径。".to_owned())
        }
        _ => Err("界面字体设置包含不支持的字体来源。".to_owned()),
    }
}

pub(crate) fn validate_selection(selection: &FontSelection) -> Result<(), String> {
    if let FontSelection::Runtime(relative_path) = selection {
        load_runtime_font(relative_path).map(|_| ())?;
    }
    Ok(())
}

pub(crate) fn apply_selection(
    context: &Context,
    selection: &FontSelection,
) -> Result<(), String> {
    let mut definitions = FontDefinitions::default();
    let mut preferred_fonts = Vec::new();

    if let FontSelection::Runtime(relative_path) = selection {
        let font = load_runtime_font(relative_path)?;
        insert_font(&mut definitions, SELECTED_FONT_ID, font, &mut preferred_fonts);
    }

    if let Some(font) = load_system_font(&["segoeui.ttf", "arial.ttf"]) {
        insert_font(
            &mut definitions,
            SYSTEM_UI_FONT_ID,
            font,
            &mut preferred_fonts,
        );
    }
    if let Some(font) = load_system_font(&["msyh.ttc", "simhei.ttf", "Deng.ttf", "simsun.ttc"])
    {
        insert_font(
            &mut definitions,
            SYSTEM_CJK_FONT_ID,
            font,
            &mut preferred_fonts,
        );
    }

    if preferred_fonts.is_empty() {
        return Err("没有找到可读取的 Windows 系统字体；保留 egui 默认字体。".to_owned());
    }
    for family in definitions.families.values_mut() {
        family.retain(|name| !preferred_fonts.contains(name));
        let mut preferred = preferred_fonts.clone();
        preferred.append(family);
        *family = preferred;
    }
    context.set_fonts(definitions);
    Ok(())
}

pub(crate) fn save_selection(selection: &FontSelection) -> Result<(), String> {
    let relative_font_path = if let FontSelection::Runtime(relative_path) = selection {
        validate_selection(selection)?;
        Some(
            safe_relative_path(relative_path)
                .ok_or_else(|| "拒绝保存字体库之外的路径。".to_owned())?,
        )
    } else {
        None
    };
    let path = preferences_path()?;
    let mut preferences = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .map_err(|error| format!("无法解析现有界面设置：{error}"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(format!("无法读取现有界面设置：{error}")),
    };
    let object = preferences
        .as_object_mut()
        .ok_or_else(|| "界面设置文件顶层必须是 JSON 对象。".to_owned())?;
    let font = match selection {
        FontSelection::System => json!({ "source": "system" }),
        FontSelection::Runtime(_) => json!({
            "source": "runtime",
            "path": path_to_config_string(
                relative_font_path
                    .as_deref()
                    .ok_or_else(|| "字体相对路径缺失。".to_owned())?,
            ),
        }),
    };
    object.insert("font".to_owned(), font);

    let parent = path
        .parent()
        .ok_or_else(|| "界面字体设置缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("无法创建界面设置目录：{error}"))?;
    let bytes = serde_json::to_vec_pretty(&preferences)
        .map_err(|error| format!("无法序列化界面字体设置：{error}"))?;
    fs::write(path, bytes).map_err(|error| format!("无法保存界面字体设置：{error}"))
}

fn insert_font(
    definitions: &mut FontDefinitions,
    name: &str,
    bytes: Vec<u8>,
    preferred_fonts: &mut Vec<String>,
) {
    definitions
        .font_data
        .insert(name.to_owned(), FontData::from_owned(bytes));
    preferred_fonts.push(name.to_owned());
}

fn load_system_font(candidates: &[&str]) -> Option<Vec<u8>> {
    let windows_directory = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let font_directory = windows_directory.join("Fonts");
    candidates
        .iter()
        .find_map(|name| read_valid_font(&font_directory.join(name)).ok())
}

fn load_runtime_font(relative_path: &str) -> Result<Vec<u8>, String> {
    let relative_path = safe_relative_path(relative_path)
        .ok_or_else(|| "字体路径必须是字体库内的相对路径。".to_owned())?;
    let (font_root, supported_extensions) = font_library_root()?;
    let canonical_root = fs::canonicalize(&font_root)
        .map_err(|error| format!("无法读取字体库目录：{error}"))?;
    let candidate = font_root.join(&relative_path);
    let canonical_candidate = fs::canonicalize(&candidate)
        .map_err(|error| format!("字体文件不存在或无法访问：{error}"))?;
    if !canonical_candidate.starts_with(&canonical_root) {
        return Err("拒绝读取字体库目录之外的文件。".to_owned());
    }
    let extension = canonical_candidate
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "字体文件扩展名无效。".to_owned())?;
    if !supported_extensions.contains(&extension) {
        return Err("该字体格式不在配置支持的类型中。".to_owned());
    }
    read_valid_font(&canonical_candidate)
}

fn read_valid_font(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::metadata(path).map_err(|error| format!("无法读取字体信息：{error}"))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_FONT_FILE_BYTES {
        return Err("字体文件为空、类型不正确或超过 128 MiB。".to_owned());
    }
    let font = fs::read(path).map_err(|error| format!("无法读取字体文件：{error}"))?;
    ab_glyph::FontRef::try_from_slice(&font)
        .map_err(|_| "字体格式不受支持或字体文件已损坏。".to_owned())?;
    Ok(font)
}

fn collect_fonts(
    font_root: &Path,
    directory: &Path,
    supported_extensions: &[String],
    depth: usize,
    visited_directories: &mut HashSet<String>,
    fonts: &mut Vec<RuntimeFont>,
) -> Result<(), String> {
    if depth > MAX_FONT_DIRECTORY_DEPTH {
        return Ok(());
    }
    let canonical_directory = fs::canonicalize(directory)
        .map_err(|error| format!("无法解析字体目录 {}：{error}", directory.display()))?;
    if !canonical_directory.starts_with(font_root) || !canonical_directory.is_dir() {
        return Ok(());
    }
    let directory_key = canonical_directory.to_string_lossy().to_lowercase();
    if !visited_directories.insert(directory_key) {
        return Ok(());
    }
    let entries = fs::read_dir(&canonical_directory).map_err(|error| {
        format!("无法扫描字体目录 {}：{error}", canonical_directory.display())
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("无法读取字体目录项目：{error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("无法读取字体项目类型：{error}"))?;
        let path = entry.path();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_fonts(
                font_root,
                &path,
                supported_extensions,
                depth + 1,
                visited_directories,
                fonts,
            )?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let canonical_path = fs::canonicalize(&path)
            .map_err(|error| format!("无法解析字体文件 {}：{error}", path.display()))?;
        if !canonical_path.starts_with(font_root) {
            continue;
        }
        let extension = canonical_path
            .extension()
            .and_then(OsStr::to_str)
            .map(str::to_ascii_lowercase);
        if !extension
            .as_ref()
            .is_some_and(|extension| supported_extensions.contains(extension))
        {
            continue;
        }
        if fonts.len() >= MAX_FONT_CATALOG_ITEMS {
            return Err(format!(
                "字体库超过 {} 个候选文件，已停止扫描。",
                MAX_FONT_CATALOG_ITEMS
            ));
        }
        let relative_path = canonical_path
            .strip_prefix(font_root)
            .map_err(|_| "扫描到字体库之外的文件。".to_owned())?;
        fonts.push(RuntimeFont {
            relative_path: path_to_config_string(relative_path),
        });
    }
    Ok(())
}

fn font_library_root() -> Result<(PathBuf, Vec<String>), String> {
    let root = application_root()?;
    let config_path = root.join(FONT_CONFIG_PATH);
    let config: Value = serde_json::from_slice(
        &fs::read(&config_path).map_err(|error| format!("无法读取字体库配置：{error}"))?,
    )
    .map_err(|error| format!("字体库配置格式错误：{error}"))?;
    let runtime = config
        .get("runtime")
        .ok_or_else(|| "字体库配置缺少 runtime 节点。".to_owned())?;
    let library_directory = runtime
        .get("font_library_directory")
        .and_then(Value::as_str)
        .ok_or_else(|| "字体库配置缺少 font_library_directory。".to_owned())?;
    let relative_directory = safe_relative_path(library_directory)
        .ok_or_else(|| "字体库目录必须是应用目录下的相对路径。".to_owned())?;
    let extensions = runtime
        .get("supported_extensions")
        .and_then(Value::as_array)
        .ok_or_else(|| "字体库配置缺少 supported_extensions。".to_owned())?
        .iter()
        .filter_map(Value::as_str)
        .map(|extension| extension.trim_start_matches('.').to_ascii_lowercase())
        .filter(|extension| !extension.is_empty())
        .collect::<Vec<_>>();
    if extensions.is_empty() {
        return Err("字体库配置没有受支持的字体格式。".to_owned());
    }
    let root = fs::canonicalize(&root).map_err(|error| format!("无法定位应用目录：{error}"))?;
    let font_root = fs::canonicalize(root.join(relative_directory))
        .map_err(|error| format!("字体库目录不存在或无法访问：{error}"))?;
    if !font_root.starts_with(&root) || !font_root.is_dir() {
        return Err("字体库目录必须位于应用目录内。".to_owned());
    }
    Ok((font_root, extensions))
}

fn application_root() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        candidates.extend(executable.ancestors().map(Path::to_path_buf));
    }
    candidates.extend(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(Path::to_path_buf),
    );
    candidates
        .into_iter()
        .find(|candidate| candidate.join(FONT_CONFIG_PATH).is_file())
        .ok_or_else(|| "无法定位 configs/MapleMono.json。".to_owned())
}

fn preferences_path() -> Result<PathBuf, String> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 LOCALAPPDATA，无法保存界面字体选择。".to_owned())?;
    if !local_app_data.is_absolute() {
        return Err("LOCALAPPDATA 必须为绝对路径，无法保存界面字体选择。".to_owned());
    }
    Ok(local_app_data.join(FONT_PREFERENCES_PATH))
}

fn safe_relative_path(value: &str) -> Option<PathBuf> {
    let path = PathBuf::from(value);
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(path)
}

fn path_to_config_string(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
