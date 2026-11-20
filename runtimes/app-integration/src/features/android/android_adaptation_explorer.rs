use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_page_identity::AndroidPageIdentityExpectation;
use app_core::android_window_identity::{
    AndroidWindowIdentitySnapshot, AndroidWindowOwner, AndroidWindowOwnerObservation,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::collections::{HashMap, HashSet};
use std::thread;
use std::time::{Duration, Instant};

use crate::android_ui_automation::{contains_switch_descendant, is_switch_control};
use crate::{
    AndroidDeviceSession, AndroidUiAutomation, AndroidUiHierarchy, AndroidUiNode,
    AndroidWindowIdentityProvider,
};

const MAX_PACKAGES: usize = 128;
const MAX_ROWS: usize = 20_000;
const MAX_FIELD_BYTES: usize = 4_096;
const MAX_TSV_BYTES: usize = 1024 * 1024;
const MAX_MENU_ENTRIES: usize = 25;
const MAX_PAGE_SCROLLS: usize = 8;
const MAX_ENTRY_SEARCH_SCROLLS: usize = 3;
const MAX_BACK_STEPS: usize = 3;
const MAX_RECOVERIES: usize = 2;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(8);
const PAGE_CHANGE_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(150);

const MY_LABELS: &[&str] = &["我的", "我", "个人中心", "更多"];
const SETTINGS_LABELS: &[&str] = &["设置", "设置中心"];
const AD_TERMS: &[&str] = &[
    "广告",
    "推荐",
    "推送",
    "营销",
    "资讯",
    "热搜",
    "热点",
    "热榜",
    "热门",
    "榜单",
    "个性化",
    "活动",
    "福利",
    "运营",
    "精选",
    "猜你",
    "推广",
    "开屏",
    "摇一摇",
    "轮播",
    "提示词",
    "兴趣",
    "定向",
    "商业",
    "优惠",
    "画报",
    "新闻",
];
const ENTRY_SKIP_TERMS: &[&str] = &[
    "侧边栏",
    "返回",
    "关于",
    "检查更新",
    "版本",
    "清单",
    "协议",
    "声明",
    "权限",
    "授权",
    "允许",
    "拒绝",
    "同意",
    "接受",
    "禁止",
    "取消",
    "以后再说",
    "帮助",
    "客服",
    "反馈",
    "退出",
    "注销",
    "账号",
    "缓存",
    "清除",
    "恢复默认",
    "备案",
    "许可",
    "开源",
];
const STATE_WORDS: &[&str] = &["已开启", "已关闭", "开启", "关闭", "未开启", "开", "关"];

#[derive(Clone, Debug, Default)]
pub struct AndroidAdaptationExplorer;

#[derive(Clone, Debug, Default)]
pub struct AndroidAdaptationExplorationReport {
    pub brand: String,
    pub model: String,
    pub android_release: String,
    pub candidate_packages: usize,
    pub attempted_packages: usize,
    pub stopped_early: bool,
    pub rows: Vec<AndroidAdaptationExplorationRow>,
}

#[derive(Clone, Debug, Default)]
pub struct AndroidAdaptationExplorationRow {
    pub package_name: String,
    pub page: String,
    pub title: String,
    pub state: String,
    pub suspected_ad: bool,
}

impl AndroidAdaptationExplorationReport {
    /// Builds the upstream six-column TSV in memory. The caller must write it only to the
    /// explicitly selected local output file; raw labels must not be logged or uploaded.
    pub fn to_tsv(&self) -> Result<Vec<u8>, AppError> {
        if self.rows.len() > MAX_ROWS {
            return Err(AppError::new("Android 探路行数超过本机 TSV 输出上限。"));
        }
        let mut output = String::from("包名\t页面\t开关\t状态\t像广告\t人工勾选\n");
        output.push_str(
            "# 在末列写「关」挑出要关闭的开关，再按 android adapt gen 的说明生成非执行草稿。\n",
        );
        for row in &self.rows {
            for field in [
                row.package_name.as_str(),
                row.page.as_str(),
                row.title.as_str(),
                row.state.as_str(),
                if row.suspected_ad { "★" } else { "" },
                "",
            ] {
                output.push_str(&tsv_field(field)?);
                output.push('\t');
            }
            output.pop();
            output.push('\n');
            if output.len() > MAX_TSV_BYTES {
                return Err(AppError::new("Android 探路 TSV 超过 1 MiB 输出限制。"));
            }
        }
        Ok(output.into_bytes())
    }
}

impl AndroidAdaptationExplorer {
    /// Walks vendor-app settings pages without changing switches, then returns a bounded TSV
    /// payload for the caller to save locally. Every device command uses the session's explicit
    /// serial; a page or window owner mismatch stops the current app before another tap.
    pub fn explore(
        &self,
        session: &AndroidDeviceSession,
        device: &AndroidDeviceInfo,
        packages: &[String],
        cancellation: &CancellationToken,
    ) -> Result<AndroidAdaptationExplorationReport, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        if device.connection_state != AndroidConnectionState::Device
            || device.serial.is_empty()
            || session.serial() != device.serial
        {
            return Err(AppError::new(
                "Android 探路必须绑定当前明确选择且已连接的设备。",
            ));
        }

        let packages = if packages.is_empty() {
            discover_vendor_packages(session, cancellation)?
        } else {
            validate_requested_packages(packages)?
        };
        if packages.len() > MAX_PACKAGES {
            return Err(AppError::new("Android 探路包数量超过 128 个本机上限。"));
        }

        let mut report = AndroidAdaptationExplorationReport {
            brand: clean_device_field(&device.brand, 64)?,
            model: clean_device_field(&device.model, 128)?,
            android_release: clean_device_field(&device.android_release, 64)?,
            candidate_packages: packages.len(),
            attempted_packages: 0,
            stopped_early: false,
            rows: Vec::new(),
        };
        for package in packages {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 机型探路已取消。"));
            }
            report.attempted_packages += 1;
            match explore_package(session, &package, cancellation) {
                Ok(mut rows) => append_rows(&mut report.rows, &mut rows)?,
                Err(_) if cancellation.is_cancelled() => {
                    return Err(AppError::new("Android 机型探路已取消。"));
                }
                Err(_) => {
                    append_rows(
                        &mut report.rows,
                        &mut vec![error_row(&package, "状态未能安全确认，已停止本批探路")],
                    )?;
                    report.stopped_early = true;
                    // A shell/owner failure can mean the phone disconnected or another app took
                    // focus. Stop this batch rather than issuing more commands on an unknown UI.
                    break;
                }
            }
        }
        report.to_tsv()?;
        Ok(report)
    }
}

fn explore_package(
    session: &AndroidDeviceSession,
    package: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<AndroidAdaptationExplorationRow>, AppError> {
    let Some((settings_page, settings_rows)) = open_settings(session, package, cancellation)?
    else {
        return Ok(vec![error_row(package, "未找到设置入口或页面不适合探路")]);
    };
    let mut rows = read_page(
        session,
        package,
        &["设置"],
        settings_page.clone(),
        cancellation,
    )?;
    let menu = settings_rows
        .into_iter()
        .take(MAX_MENU_ENTRIES)
        .collect::<Vec<_>>();
    let mut home = settings_home_anchor(&settings_page, &menu);
    let mut visited = HashSet::new();
    let mut recoveries = 0;
    let automation = AndroidUiAutomation::new(session.clone());

    for entry in menu {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        if !visited.insert(entry.clone()) {
            continue;
        }
        let current = match observe_app_page(session, package, cancellation) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                recoveries += 1;
                if recoveries > MAX_RECOVERIES {
                    rows.push(error_row(package, "无法确认设置页归属，已中断此应用探路"));
                    break;
                }
                let Some((page, entries)) = open_settings(session, package, cancellation)? else {
                    rows.push(error_row(package, "重新进入设置页失败，已中断此应用探路"));
                    break;
                };
                home = settings_home_anchor(&page, &entries);
                page
            }
        };
        let Some(child) = tap_label_and_wait(
            session,
            &automation,
            package,
            &entry,
            false,
            current,
            cancellation,
        )?
        else {
            continue;
        };
        let mut child_rows = read_page(session, package, &["设置", &entry], child, cancellation)?;
        append_rows(&mut rows, &mut child_rows)?;

        if back_to_settings_home(session, package, &home, cancellation)? {
            continue;
        }
        recoveries += 1;
        if recoveries > MAX_RECOVERIES {
            rows.push(error_row(package, "返回设置页并恢复失败，已停止此应用探路"));
            break;
        }
        let Some((page, entries)) = open_settings(session, package, cancellation)? else {
            rows.push(error_row(package, "重新进入设置页失败，已停止此应用探路"));
            break;
        };
        home = settings_home_anchor(&page, &entries);
    }

    force_stop_package(session, package, cancellation)?;
    Ok(rows)
}

fn open_settings(
    session: &AndroidDeviceSession,
    package: &str,
    cancellation: &CancellationToken,
) -> Result<Option<(PageSnapshot, Vec<String>)>, AppError> {
    start_package(session, package, cancellation)?;
    let automation = AndroidUiAutomation::new(session.clone());
    let mut page = observe_app_page(session, package, cancellation)?;
    if looks_like_consent_page(&page.hierarchy, package) {
        return Ok(None);
    }

    if let Some(target) = find_label_target(&page.hierarchy, package, MY_LABELS, true) {
        if let Some(next) = tap_target_and_wait(
            session,
            &automation,
            package,
            target,
            page.clone(),
            cancellation,
        )? {
            page = next;
        }
    }

    let mut found_settings = None;
    for scroll_index in 0..=MAX_ENTRY_SEARCH_SCROLLS {
        if let Some(target) = find_label_target(&page.hierarchy, package, SETTINGS_LABELS, false) {
            found_settings = Some(target);
            break;
        }
        if scroll_index == MAX_ENTRY_SEARCH_SCROLLS
            || !scroll_page(session, &automation, package, &page, false, cancellation)?
        {
            break;
        }
        let signature = page.signature();
        let Some(next) = wait_for_change(
            session,
            package,
            &signature,
            PAGE_CHANGE_TIMEOUT,
            cancellation,
        )?
        else {
            break;
        };
        page = next;
    }
    let Some(target) = found_settings else {
        return Ok(None);
    };
    let Some(page) =
        tap_target_and_wait(session, &automation, package, target, page, cancellation)?
    else {
        return Ok(None);
    };
    if looks_like_consent_page(&page.hierarchy, package) {
        return Ok(None);
    }
    let menu = navigation_entries(&page.hierarchy, package);
    Ok(Some((page, menu)))
}

fn start_package(
    session: &AndroidDeviceSession,
    package: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 机型探路已取消。"));
    }
    session.with_exclusive(|session| {
        let stop = session.run_shell_locked(&["am", "force-stop", package])?;
        ensure_shell_success(&stop, "关闭先前的应用页面")?;
        let launch = session.run_shell_locked(&[
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ])?;
        ensure_shell_success(&launch, "启动待探路的应用")
    })?;
    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    loop {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        let identity = AndroidWindowIdentityProvider.observe(session, cancellation)?;
        if owner_package(&identity.focused_app).as_deref() == Some(package)
            && owner_package(&identity.current_focus).as_deref() == Some(package)
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(AppError::new("待探路的应用未能安全进入前台；未继续点击。"));
        }
        sleep_cancellable(POLL_INTERVAL, cancellation)?;
    }
}

fn force_stop_package(
    session: &AndroidDeviceSession,
    package: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 机型探路已取消；应用状态未确认。"));
    }
    let output = run_shell_exclusive(session, &["am", "force-stop", package])?;
    ensure_shell_success(&output, "结束本次探路的应用")
}

fn observe_app_page(
    session: &AndroidDeviceSession,
    package: &str,
    cancellation: &CancellationToken,
) -> Result<PageSnapshot, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 机型探路已取消。"));
    }
    let before = AndroidWindowIdentityProvider.observe(session, cancellation)?;
    let hierarchy = session.read_hierarchy()?;
    let after = AndroidWindowIdentityProvider.observe(session, cancellation)?;
    if before != after {
        return Err(AppError::new("页面读取期间窗口归属发生变化；已停止探路。"));
    }
    let owner = exact_owner(&after)
        .filter(|owner| owner.package_name == package)
        .ok_or_else(|| AppError::new("当前前台不是待探路应用；未继续操作。"))?;
    if !hierarchy.nodes.iter().any(|node| {
        node.package_name == package && node.visible && node.bounds.within(hierarchy.screen)
    }) {
        return Err(AppError::new("待探路应用当前页面不可见；未继续操作。"));
    }
    Ok(PageSnapshot { owner, hierarchy })
}

fn tap_label_and_wait(
    session: &AndroidDeviceSession,
    automation: &AndroidUiAutomation,
    package: &str,
    label: &str,
    tab: bool,
    mut page: PageSnapshot,
    cancellation: &CancellationToken,
) -> Result<Option<PageSnapshot>, AppError> {
    for search_index in 0..=MAX_ENTRY_SEARCH_SCROLLS {
        if let Some(target) = find_label_target(&page.hierarchy, package, &[label], tab) {
            return tap_target_and_wait(session, automation, package, target, page, cancellation);
        }
        if tab || search_index == MAX_ENTRY_SEARCH_SCROLLS {
            break;
        }
        let before = page.signature();
        if !scroll_page(session, automation, package, &page, false, cancellation)? {
            break;
        }
        let Some(next) =
            wait_for_change(session, package, &before, PAGE_CHANGE_TIMEOUT, cancellation)?
        else {
            break;
        };
        page = next;
    }
    let _ = scroll_to_top(session, automation, package, page, cancellation)?;
    Ok(None)
}

fn tap_target_and_wait(
    session: &AndroidDeviceSession,
    automation: &AndroidUiAutomation,
    package: &str,
    target: AndroidUiNode,
    page: PageSnapshot,
    cancellation: &CancellationToken,
) -> Result<Option<PageSnapshot>, AppError> {
    let Some(expectation) = page.expectation() else {
        return Ok(None);
    };
    let before = page.signature();
    automation.tap_navigation_entry(&target, &expectation, cancellation)?;
    wait_for_change(session, package, &before, PAGE_CHANGE_TIMEOUT, cancellation)
}

fn scroll_page(
    _session: &AndroidDeviceSession,
    automation: &AndroidUiAutomation,
    package: &str,
    page: &PageSnapshot,
    up: bool,
    cancellation: &CancellationToken,
) -> Result<bool, AppError> {
    if page.owner.package_name != package {
        return Ok(false);
    }
    let Some(expectation) = page.expectation() else {
        return Ok(false);
    };
    automation.scroll_read_only_page(&expectation, up, cancellation)
}

fn wait_for_change(
    session: &AndroidDeviceSession,
    package: &str,
    before: &str,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<Option<PageSnapshot>, AppError> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        if let Ok(snapshot) = observe_app_page(session, package, cancellation) {
            if snapshot.signature() != before {
                return Ok(Some(snapshot));
            }
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep_cancellable(POLL_INTERVAL, cancellation)?;
    }
}

fn back_to_settings_home(
    session: &AndroidDeviceSession,
    package: &str,
    home: &SettingsHomeAnchor,
    cancellation: &CancellationToken,
) -> Result<bool, AppError> {
    let automation = AndroidUiAutomation::new(session.clone());
    for _ in 0..MAX_BACK_STEPS {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        let current = match observe_app_page(session, package, cancellation) {
            Ok(snapshot) => snapshot,
            Err(_) => return Ok(false),
        };
        if home.matches(&current) {
            return Ok(true);
        }
        let Some(expectation) = current.expectation() else {
            return Ok(false);
        };
        let signature = current.signature();
        if automation
            .back_read_only_page(&expectation, cancellation)
            .is_err()
        {
            return Ok(false);
        }
        let Some(next) = wait_for_change(
            session,
            package,
            &signature,
            PAGE_CHANGE_TIMEOUT,
            cancellation,
        )?
        else {
            return Ok(false);
        };
        if home.matches(&next) {
            return Ok(true);
        }
    }
    Ok(observe_app_page(session, package, cancellation)
        .map(|snapshot| home.matches(&snapshot))
        .unwrap_or(false))
}

fn read_page(
    session: &AndroidDeviceSession,
    package: &str,
    page_labels: &[&str],
    mut snapshot: PageSnapshot,
    cancellation: &CancellationToken,
) -> Result<Vec<AndroidAdaptationExplorationRow>, AppError> {
    let mut rows = Vec::new();
    let mut seen_titles = HashSet::new();
    for scroll_index in 0..MAX_PAGE_SCROLLS {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        for (title, state) in switch_rows(&snapshot.hierarchy, package)? {
            if seen_titles.insert(title.clone()) {
                let row = AndroidAdaptationExplorationRow {
                    package_name: package.to_owned(),
                    page: page_labels.join(" > "),
                    suspected_ad: contains_any(&title, AD_TERMS),
                    title,
                    state,
                };
                rows.push(row);
                if rows.len() > MAX_ROWS {
                    return Err(AppError::new("Android 探路行数超过 20,000 条本机上限。"));
                }
            }
        }
        if rows.len() > MAX_ROWS || snapshot_texts(&snapshot.hierarchy, package).is_empty() {
            break;
        }
        if rows.len() > MAX_ROWS || scroll_index + 1 == MAX_PAGE_SCROLLS {
            break;
        }
        let before_signature = snapshot.signature();
        let before_texts = snapshot_texts(&snapshot.hierarchy, package);
        let automation = AndroidUiAutomation::new(session.clone());
        if !scroll_page(
            session,
            &automation,
            package,
            &snapshot,
            false,
            cancellation,
        )? {
            break;
        }
        let Some(next) = wait_for_change(
            session,
            package,
            &before_signature,
            PAGE_CHANGE_TIMEOUT,
            cancellation,
        )?
        else {
            break;
        };
        let after_texts = snapshot_texts(&next.hierarchy, package);
        if after_texts.is_subset(&before_texts) {
            break;
        }
        snapshot = next;
    }

    let automation = AndroidUiAutomation::new(session.clone());
    let _ = scroll_to_top(session, &automation, package, snapshot, cancellation)?;
    Ok(rows)
}

fn scroll_to_top(
    session: &AndroidDeviceSession,
    automation: &AndroidUiAutomation,
    package: &str,
    mut snapshot: PageSnapshot,
    cancellation: &CancellationToken,
) -> Result<PageSnapshot, AppError> {
    for _ in 0..6 {
        let before = snapshot.signature();
        if !scroll_page(session, automation, package, &snapshot, true, cancellation)? {
            break;
        }
        let Some(next) =
            wait_for_change(session, package, &before, PAGE_CHANGE_TIMEOUT, cancellation)?
        else {
            break;
        };
        if next.signature() == before {
            break;
        }
        snapshot = next;
    }
    Ok(snapshot)
}

fn navigation_entries(hierarchy: &AndroidUiHierarchy, package: &str) -> Vec<String> {
    let switch_rows = hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.package_name == package
                && node.visible
                && node.bounds.within(hierarchy.screen)
                && is_switch_control(node)
        })
        .map(|node| node.bounds.center().1 / 60)
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for node in &hierarchy.nodes {
        if node.package_name != package
            || !node.visible
            || !node.bounds.within(hierarchy.screen)
            || node.bounds.center().1 < hierarchy.screen.height as i32 / 10
            || node.bounds.left > hierarchy.screen.width as i32 / 2
        {
            continue;
        }
        let Some(text) = display_text(node) else {
            continue;
        };
        let character_count = text.chars().count();
        if !(2..=12).contains(&character_count)
            || switch_rows.contains(&(node.bounds.center().1 / 60))
            || contains_any(&text, ENTRY_SKIP_TERMS)
            || is_value_label(&text)
            || !seen.insert(text.clone())
        {
            continue;
        }
        entries.push(text);
        if entries.len() == MAX_MENU_ENTRIES {
            break;
        }
    }
    entries
}

fn find_label_target(
    hierarchy: &AndroidUiHierarchy,
    package: &str,
    labels: &[&str],
    tab: bool,
) -> Option<AndroidUiNode> {
    let mut target_indices = HashSet::new();
    for (text_index, node) in hierarchy.nodes.iter().enumerate() {
        if node.package_name != package || !node.visible || !node.bounds.within(hierarchy.screen) {
            continue;
        }
        let Some(text) = display_text(node) else {
            continue;
        };
        if !labels.iter().any(|label| text_matches(&text, label, tab)) {
            continue;
        }
        if tab && node.bounds.center().1 < hierarchy.screen.height as i32 * 85 / 100 {
            continue;
        }
        let mut current = Some(text_index);
        let mut found = None;
        for _ in 0..8 {
            let Some(index) = current else { break };
            let Some(candidate) = hierarchy.nodes.get(index) else {
                break;
            };
            if candidate.package_name != package {
                break;
            }
            if candidate.clickable
                && candidate.visible
                && candidate.enabled
                && !candidate.checkable
                && !is_switch_control(candidate)
                && !contains_switch_descendant(hierarchy, index)
            {
                found = Some(index);
                break;
            }
            current = candidate.parent_index;
        }
        if let Some(index) = found {
            target_indices.insert(index);
        }
    }
    if target_indices.len() != 1 {
        return None;
    }
    target_indices
        .into_iter()
        .next()
        .and_then(|index| hierarchy.nodes.get(index).cloned())
}

fn switch_rows(
    hierarchy: &AndroidUiHierarchy,
    package: &str,
) -> Result<Vec<(String, String)>, AppError> {
    let descendant_texts = descendant_text_indices(hierarchy);
    let mut rows = Vec::new();
    for (index, node) in hierarchy.nodes.iter().enumerate() {
        if node.package_name != package
            || !node.visible
            || !node.bounds.within(hierarchy.screen)
            || !is_switch_control(node)
        {
            continue;
        }
        let title = switch_title(hierarchy, index, package, &descendant_texts);
        if title.is_empty() {
            continue;
        }
        let state = if node.checked_known {
            if node.checked {
                "开"
            } else {
                "关"
            }
        } else {
            "未知"
        };
        rows.push((
            clean_device_field(&title, MAX_FIELD_BYTES)?,
            state.to_owned(),
        ));
    }
    Ok(rows)
}

fn switch_title(
    hierarchy: &AndroidUiHierarchy,
    switch_index: usize,
    package: &str,
    descendant_texts: &[Vec<usize>],
) -> String {
    let Some(switch) = hierarchy.nodes.get(switch_index) else {
        return String::new();
    };
    let switch_bounds = switch.bounds;
    let center_y = switch_bounds.center().1;
    let own_label = display_text(switch)
        .filter(|text| !STATE_WORDS.contains(&text.as_str()))
        .unwrap_or_default();
    let mut ancestor = Some(switch_index);
    for _ in 0..6 {
        let Some(ancestor_index) = ancestor else {
            break;
        };
        let Some(container) = hierarchy.nodes.get(ancestor_index) else {
            break;
        };
        let mut candidates = descendant_texts
            .get(ancestor_index)
            .into_iter()
            .flatten()
            .filter_map(|index| hierarchy.nodes.get(*index))
            .filter(|node| {
                node.package_name == package && node.visible && node.bounds.within(hierarchy.screen)
            })
            .filter_map(|node| {
                let text = display_text(node)?;
                if text.is_empty() || STATE_WORDS.contains(&text.as_str()) {
                    return None;
                }
                Some((node.bounds.top, node.bounds.left, node.bounds.bottom, text))
            })
            .collect::<Vec<_>>();
        if !candidates.is_empty() {
            let container_height = container.bounds.bottom - container.bounds.top;
            let switch_height = switch_bounds.bottom - switch_bounds.top;
            if container_height
                <= (hierarchy.screen.height as i32 * 18 / 100).max(switch_height * 3)
            {
                candidates.sort_by(|left, right| (left.0, left.1).cmp(&(right.0, right.1)));
                return candidates[0].3.clone();
            }
            candidates.sort_by_key(|(top, _, bottom, text)| {
                let distance = if *top <= center_y && center_y <= *bottom {
                    0
                } else {
                    (*top - center_y).abs().min((*bottom - center_y).abs())
                };
                (distance, *top, text.clone())
            });
            let distance = if candidates[0].0 <= center_y && center_y <= candidates[0].2 {
                0
            } else {
                (candidates[0].0 - center_y)
                    .abs()
                    .min((candidates[0].2 - center_y).abs())
            };
            if distance <= 60.max(switch_height) {
                return candidates[0].3.clone();
            }
        }
        ancestor = container.parent_index;
    }
    own_label
}

fn descendant_text_indices(hierarchy: &AndroidUiHierarchy) -> Vec<Vec<usize>> {
    let mut result = vec![Vec::new(); hierarchy.nodes.len()];
    for (index, node) in hierarchy.nodes.iter().enumerate() {
        if display_text(node).is_none() {
            continue;
        }
        let mut current = Some(index);
        let mut depth = 0;
        while let Some(ancestor) = current {
            if let Some(entries) = result.get_mut(ancestor) {
                entries.push(index);
            }
            if depth >= 64 {
                break;
            }
            current = hierarchy
                .nodes
                .get(ancestor)
                .and_then(|node| node.parent_index);
            depth += 1;
        }
    }
    result
}

fn settings_home_anchor(snapshot: &PageSnapshot, menu: &[String]) -> SettingsHomeAnchor {
    SettingsHomeAnchor {
        package: snapshot.owner.package_name.clone(),
        component: snapshot.owner.component_name.clone(),
        signature: snapshot.signature(),
        menu_markers: menu.iter().take(3).cloned().collect(),
    }
}

fn discover_vendor_packages(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<Vec<String>, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 机型探路已取消。"));
    }
    let output = run_shell_exclusive(
        session,
        &[
            "cmd",
            "package",
            "query-activities",
            "--brief",
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.LAUNCHER",
        ],
    )?;
    ensure_shell_success(&output, "读取待探路的启动器应用")?;
    if output.stdout_truncated {
        return Err(AppError::new(
            "启动器应用列表超过本机读取上限；未启动应用。",
        ));
    }
    let mut packages = output
        .stdout
        .lines()
        .filter_map(|line| {
            line.trim()
                .split_once('/')
                .map(|(package, _)| package.trim())
        })
        .filter(|package| valid_package_name(package) && is_vendor_package(package))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    packages.sort();
    packages.dedup();
    if packages.len() > MAX_PACKAGES {
        return Err(AppError::new(
            "厂商启动器应用超过 128 个本机上限；未启动任何应用。",
        ));
    }
    Ok(packages)
}

fn validate_requested_packages(packages: &[String]) -> Result<Vec<String>, AppError> {
    if packages.len() > MAX_PACKAGES {
        return Err(AppError::new("Android 探路包数量超过 128 个本机上限。"));
    }
    let mut seen = HashSet::new();
    let mut validated = Vec::new();
    for package in packages {
        if !valid_package_name(package) {
            return Err(AppError::new("Android 探路包名无效；未连接设备。"));
        }
        if seen.insert(package.clone()) {
            validated.push(package.clone());
        }
    }
    Ok(validated)
}

fn is_vendor_package(package: &str) -> bool {
    let package = package.to_ascii_lowercase();
    package.starts_with("cn.honor.")
        || [
            "com.hihonor.",
            "com.honor.",
            "com.huawei.",
            "com.oplus.",
            "com.coloros.",
            "com.heytap.",
            "com.nearme.",
            "com.oppo.",
            "com.vivo.",
            "com.bbk.",
            "com.iqoo.",
            "com.miui.",
            "com.xiaomi.",
            "com.mi.",
            "com.android.browser",
        ]
        .iter()
        .any(|prefix| package.starts_with(prefix))
}

fn valid_package_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn ensure_shell_success(
    output: &crate::AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 机型探路已取消。").at_stage(stage));
    }
    if output.timed_out {
        return Err(AppError::new("Android 机型探路命令超时；已停止。 ").at_stage(stage));
    }
    if output.exit_code != Some(0) || output.stdout_truncated {
        return Err(AppError::new("Android 机型探路命令失败；已停止。").at_stage(stage));
    }
    Ok(())
}

fn exact_owner(snapshot: &AndroidWindowIdentitySnapshot) -> Option<AndroidWindowOwner> {
    let AndroidWindowOwnerObservation::Observed(current) = &snapshot.current_focus else {
        return None;
    };
    let AndroidWindowOwnerObservation::Observed(app) = &snapshot.focused_app else {
        return None;
    };
    (current == app).then(|| current.clone())
}

fn owner_package(observation: &AndroidWindowOwnerObservation) -> Option<String> {
    match observation {
        AndroidWindowOwnerObservation::Observed(owner) => Some(owner.package_name.clone()),
        _ => None,
    }
}

fn display_text(node: &AndroidUiNode) -> Option<String> {
    let text = if node.text.trim().is_empty() {
        node.content_description.trim()
    } else {
        node.text.trim()
    };
    (!text.is_empty()).then(|| text.to_owned())
}

fn text_matches(text: &str, label: &str, tab: bool) -> bool {
    if text == label {
        return true;
    }
    if !tab {
        return false;
    }
    let tail = text.rsplit([',', '，']).next().unwrap_or_default().trim();
    tail == label
        || (text.starts_with(label)
            && text[label.len()..]
                .chars()
                .next()
                .is_some_and(|character| "，,、/· \t（(：:".contains(character)))
}

fn looks_like_consent_page(hierarchy: &AndroidUiHierarchy, package: &str) -> bool {
    let texts = snapshot_texts(hierarchy, package);
    texts.len() < 30
        && texts.iter().any(|text| {
            let normalized = text.to_ascii_lowercase();
            [
                "同意",
                "接受",
                "权限",
                "允许",
                "不允许",
                "拒绝",
                "取消",
                "以后再说",
                "隐私协议",
                "用户协议",
                "服务协议",
                "授予权限",
                "privacy",
                "terms",
                "accept",
                "agree",
                "permission",
                "allow",
                "deny",
                "grant",
            ]
            .iter()
            .any(|marker| normalized.contains(&marker.to_ascii_lowercase()))
        })
}

fn is_value_label(value: &str) -> bool {
    matches!(value, "已开启" | "已关闭" | "开启" | "关闭" | "未开启")
        || value
            .chars()
            .all(|character| character.is_ascii_digit() || ".%:：/ ".contains(character))
}

fn contains_any(value: &str, words: &[&str]) -> bool {
    words.iter().any(|word| value.contains(word))
}

fn clean_device_field(value: &str, max_bytes: usize) -> Result<String, AppError> {
    let cleaned = value
        .chars()
        .map(|character| match character {
            '\t' | '\n' | '\r' => ' ',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect::<String>();
    if cleaned.len() > max_bytes {
        return Err(AppError::new("Android 探路文字字段超过本机长度上限。"));
    }
    Ok(cleaned)
}

fn tsv_field(value: &str) -> Result<String, AppError> {
    clean_device_field(value, MAX_FIELD_BYTES)
}

fn append_rows(
    destination: &mut Vec<AndroidAdaptationExplorationRow>,
    rows: &mut Vec<AndroidAdaptationExplorationRow>,
) -> Result<(), AppError> {
    if destination.len().saturating_add(rows.len()) > MAX_ROWS {
        return Err(AppError::new("Android 探路行数超过 20,000 条本机上限。"));
    }
    destination.append(rows);
    Ok(())
}

fn error_row(package: &str, message: &str) -> AndroidAdaptationExplorationRow {
    AndroidAdaptationExplorationRow {
        package_name: package.to_owned(),
        page: String::new(),
        title: format!("（{message}）"),
        state: String::new(),
        suspected_ad: false,
    }
}

fn sleep_cancellable(duration: Duration, cancellation: &CancellationToken) -> Result<(), AppError> {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        thread::sleep(POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())));
    }
    Ok(())
}

fn run_shell_exclusive(
    session: &AndroidDeviceSession,
    arguments: &[&str],
) -> Result<crate::AndroidAdbCommandOutput, AppError> {
    session.with_exclusive(|session| session.run_shell_locked(arguments))
}

fn snapshot_texts(hierarchy: &AndroidUiHierarchy, package: &str) -> HashSet<String> {
    hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.package_name == package && node.visible && node.bounds.within(hierarchy.screen)
        })
        .filter_map(display_text)
        .collect()
}

#[derive(Clone)]
struct PageSnapshot {
    owner: AndroidWindowOwner,
    hierarchy: AndroidUiHierarchy,
}

impl PageSnapshot {
    fn signature(&self) -> String {
        let mut texts = snapshot_texts(&self.hierarchy, &self.owner.package_name)
            .into_iter()
            .collect::<Vec<_>>();
        texts.sort();
        format!("{}|{}", self.owner.component_name, texts.join("\u{1f}"))
    }

    fn expectation(&self) -> Option<AndroidPageIdentityExpectation> {
        let mut values = self
            .hierarchy
            .nodes
            .iter()
            .filter(|node| {
                node.package_name == self.owner.package_name
                    && node.visible
                    && node.bounds.within(self.hierarchy.screen)
                    && !node.text.trim().is_empty()
            })
            .map(|node| (node.bounds.top, node.text.trim().to_owned()))
            .collect::<Vec<_>>();
        let mut counts = HashMap::<String, usize>::new();
        for (_, text) in &values {
            *counts.entry(text.clone()).or_default() += 1;
        }
        values.retain(|(_, text)| counts.get(text) == Some(&1));
        values.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
        let title = values.into_iter().next()?.1;
        AndroidPageIdentityExpectation::new(
            self.owner.package_name.clone(),
            self.owner.component_name.clone(),
            title,
        )
        .ok()
    }
}

#[derive(Clone)]
struct SettingsHomeAnchor {
    package: String,
    component: String,
    signature: String,
    menu_markers: Vec<String>,
}

impl SettingsHomeAnchor {
    fn matches(&self, snapshot: &PageSnapshot) -> bool {
        if self.package != snapshot.owner.package_name
            || self.component != snapshot.owner.component_name
        {
            return false;
        }
        let visible = snapshot_texts(&snapshot.hierarchy, &self.package);
        let menu_matches = self
            .menu_markers
            .iter()
            .filter(|marker| visible.contains(*marker))
            .count();
        let required_menu_matches = self.menu_markers.len().min(2);
        menu_matches >= required_menu_matches && self.signature == snapshot.signature()
    }
}
