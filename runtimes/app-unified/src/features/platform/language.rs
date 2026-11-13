use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Language {
    SimplifiedChinese,
    TraditionalChinese,
    English,
}

impl Language {
    pub(crate) fn detect() -> Self {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            let Some(locale) = std::env::var(key).ok() else {
                continue;
            };
            let locale = locale.to_ascii_lowercase();
            if locale.starts_with("zh_tw") || locale.starts_with("zh_hk") || locale.contains("hant")
            {
                return Self::TraditionalChinese;
            }
            if locale.starts_with("zh") {
                return Self::SimplifiedChinese;
            }
            if locale.starts_with("en") {
                return Self::English;
            }
        }
        Self::SimplifiedChinese
    }

    pub(crate) fn native_label(self) -> &'static str {
        match self {
            Self::SimplifiedChinese => "简体中文",
            Self::TraditionalChinese => "繁體中文",
            Self::English => "English",
        }
    }
}

pub(crate) fn text(language: Language, key: &str) -> &'static str {
    let index = match language {
        Language::SimplifiedChinese => 0,
        Language::TraditionalChinese => 1,
        Language::English => 2,
    };
    let values = match key {
        "workspace" => ["工作区", "工作區", "Workspace"],
        "material_workspace" => ["Material 工作区", "Material 工作區", "Material workspace"],
        "language" => ["语言", "語言", "Language"],
        "theme" => ["主题", "主題", "Theme"],
        "theme_system" => ["跟随系统", "跟隨系統", "System"],
        "theme_light" => ["白天模式", "日間模式", "Light"],
        "theme_dark" => ["黑夜模式", "夜間模式", "Dark"],
        "overview" => ["概览", "概覽", "Overview"],
        "kudu_dashboard" => ["Kudu 控制台", "Kudu 控制台", "Kudu dashboard"],
        "system_overview" => ["系统概览", "系統概覽", "System overview"],
        "available_integrations" => ["可用集成", "可用整合", "Available integrations"],
        "read_only_dashboard" => [
            "只读查看设备资源与防护状态。",
            "唯讀檢視裝置資源與防護狀態。",
            "Read-only device resource and protection summary.",
        ],
        "refresh_resources" => ["刷新资源", "重新整理資源", "Refresh resources"],
        "refresh_protection" => [
            "刷新防护状态",
            "重新整理防護狀態",
            "Refresh protection status",
        ],
        "device" => ["设备", "裝置", "Device"],
        "system" => ["系统", "系統", "System"],
        "cpu_usage" => ["CPU 使用率", "CPU 使用率", "CPU usage"],
        "memory" => ["内存", "記憶體", "Memory"],
        "system_disk_available" => [
            "系统盘可用空间",
            "系統磁碟可用空間",
            "System disk available",
        ],
        "protection_status" => ["防护状态", "防護狀態", "Protection status"],
        "defender_unavailable" => [
            "Microsoft Defender 状态不可用。",
            "Microsoft Defender 狀態無法使用。",
            "Microsoft Defender status is unavailable.",
        ],
        "defender_active_count_unknown" => [
            "此状态 provider 不提供活动威胁数。",
            "此狀態 provider 未提供作用中威脅數。",
            "Active threat count is not reported by this status provider.",
        ],
        "loading_resources" => [
            "正在加载设备资源…",
            "正在載入裝置資源…",
            "Loading device resources…",
        ],
        "loading_protection" => [
            "正在加载防护状态…",
            "正在載入防護狀態…",
            "Loading protection status…",
        ],
        "unavailable" => ["不可用", "無法使用", "Unavailable"],
        "usage" => ["使用率", "使用率", "Usage"],
        "enabled" => ["已启用", "已啟用", "Enabled"],
        "disabled" => ["未启用", "未啟用", "Disabled"],
        "quick_scan" => ["快速扫描", "快速掃描", "Quick scan"],
        "full_scan" => ["完整扫描", "完整掃描", "Full scan"],
        "days_ago" => ["天前", "天前", "days ago"],
        "preferences_unavailable" => [
            "偏好设置无法读取或保存",
            "偏好設定無法讀取或儲存",
            "Preferences could not be loaded or saved",
        ],
        "installed_applications" => ["个已安装应用", "個已安裝應用程式", "installed applications"],
        "real_time_protection" => ["实时防护", "即時防護", "real-time protection"],
        "resource_not_available_yet" => [
            "设备资源采样尚不可用。",
            "裝置資源取樣尚無法使用。",
            "Device resource sample is not available yet.",
        ],
        "nav_overview" => ["概览", "概覽", "Overview"],
        "nav_android_help" => ["Android 帮助", "Android 說明", "Android help"],
        "nav_android_devices" => ["Android 设备", "Android 裝置", "Android devices"],
        "nav_applications" => ["应用程序", "應用程式", "Applications"],
        "nav_software_uninstaller" => ["软件卸载", "軟體解除安裝", "Software uninstaller"],
        "nav_context_menu" => ["右键菜单", "快顯功能表", "Context menu"],
        "nav_windows_activation" => ["Windows 激活", "Windows 啟用", "Windows activation"],
        "nav_service_manager" => ["服务管理", "服務管理", "Service manager"],
        "nav_recovery_center" => ["恢复中心", "復原中心", "Recovery center"],
        "nav_driver_manager" => ["驱动管理", "驅動程式管理", "Driver manager"],
        "nav_app_debloater" => ["应用精简", "應用程式精簡", "App debloater"],
        "nav_win11_debloat" => ["Win11 精简", "Win11 精簡", "Win11 Debloat"],
        "nav_packages" => ["软件包", "套件", "Packages"],
        "nav_security" => ["安全", "安全性", "Security"],
        "nav_cleanup" => ["清理", "清理", "Cleanup"],
        "nav_monitoring" => ["监控", "監控", "Monitoring"],
        "nav_automation" => ["自动化", "自動化", "Automation"],
        "nav_startup" => ["启动项", "啟動項目", "Startup items"],
        "nav_hosts" => ["Hosts 文件", "Hosts 檔案", "Hosts"],
        "nav_archives" => ["压缩包", "封存檔", "Archives"],
        "nav_downloads" => ["下载", "下載", "Downloads"],
        "nav_screenshots" => ["截图", "螢幕擷取", "Screenshots"],
        "android_devices_title" => ["Android 设备", "Android 裝置", "Android devices"],
        "android_devices_disclaimer" => [
            "只读取 ADB 候选、连接列表和你明确选择的设备状态。本页不会自动选中设备或更改手机设置。",
            "只讀取 ADB 候選、連線清單和你明確選擇的裝置狀態。本頁不會自動選取裝置或變更手機設定。",
            "Reads ADB candidates, the connection list, and the status of the device you select. This page never selects a device or changes phone settings automatically.",
        ],
        "android_scan_adb" => ["扫描 ADB", "掃描 ADB", "Scan for ADB"],
        "android_read_devices" => ["读取设备列表", "讀取裝置清單", "Read device list"],
        "android_check_device" => ["检查所选设备状态", "檢查所選裝置狀態", "Check selected device"],
        "android_cancel_task" => ["取消当前任务", "取消目前工作", "Cancel current task"],
        "android_adb_candidates" => ["ADB 候选", "ADB 候選", "ADB candidates"],
        "android_adb_source_user" => ["用户指定路径", "使用者指定路徑", "User-configured path"],
        "android_adb_source_environment" => ["ADB 环境变量", "ADB 環境變數", "ADB environment variable"],
        "android_adb_source_adbutils" => ["ADBUTILS_ADB_PATH 环境变量", "ADBUTILS_ADB_PATH 環境變數", "ADBUTILS_ADB_PATH environment variable"],
        "android_adb_source_sdk" => ["Android SDK", "Android SDK", "Android SDK"],
        "android_adb_source_path" => ["系统 PATH", "系統 PATH", "System PATH"],
        "android_adb_source_managed" => ["AntiDefender 管理副本", "AntiDefender 管理副本", "AntiDefender managed copy"],
        "android_not_scanned" => [
            "尚未扫描。扫描结果只在当前页面内存中保留，不记录可执行文件路径。",
            "尚未掃描。掃描結果只保留在目前頁面的記憶體中，不記錄執行檔路徑。",
            "Not scanned yet. Results stay in page memory; executable paths are not recorded.",
        ],
        "android_candidate_usable" => ["可用", "可用", "Available"],
        "android_candidate_unusable" => ["不可用", "無法使用", "Unavailable"],
        "android_candidate_privacy_note" => [
            "候选路径和 ADB 诊断详情不会显示或写入历史记录。请选择一个可用 ADB，再手动读取设备列表。",
            "候選路徑和 ADB 診斷詳細資料不會顯示或寫入歷程記錄。請選擇可用的 ADB，再手動讀取裝置清單。",
            "Candidate paths and ADB diagnostics are not shown or stored in history. Select an available ADB before reading devices.",
        ],
        "android_device_list" => ["设备列表", "裝置清單", "Device list"],
        "android_devices_total" => ["台", "台", "devices"],
        "android_device_serial_privacy_note" => [
            "设备序列号不显示、不写日志或持久化。最多显示前 256 台；只有已授权设备可供手动选择。",
            "裝置序號不會顯示、寫入記錄或持久化。最多顯示前 256 台；只有已授權裝置可供手動選取。",
            "Device serials are not displayed, logged, or persisted. At most 256 devices are shown; only authorized devices can be selected.",
        ],
        "android_no_connected_devices" => [
            "当前没有连接到 ADB 的 Android 设备。",
            "目前沒有連線至 ADB 的 Android 裝置。",
            "No Android devices are currently connected to ADB.",
        ],
        "android_no_adb" => [
            "未找到可用的 ADB。请安装 Android Platform-Tools 后重新扫描。",
            "找不到可用的 ADB。請安裝 Android Platform-Tools 後重新掃描。",
            "No usable ADB was found. Install Android Platform-Tools, then scan again.",
        ],
        "android_status_summary" => ["设备状态摘要", "裝置狀態摘要", "Device status summary"],
        "android_busy_scan_adb" => ["正在检查 ADB 候选…", "正在檢查 ADB 候選…", "Checking ADB candidates…"],
        "android_busy_read_devices" => ["正在读取设备列表…", "正在讀取裝置清單…", "Reading device list…"],
        "android_busy_check_device" => ["正在读取所选设备状态…", "正在讀取所選裝置狀態…", "Reading selected device status…"],
        "android_error_scan_cancelled" => ["ADB 候选扫描已取消或中断。", "ADB 候選掃描已取消或中斷。", "ADB candidate scan was cancelled or interrupted."],
        "android_error_background" => ["Android 后台任务意外结束，请重试。", "Android 背景工作意外結束，請重試。", "The Android background task stopped unexpectedly. Try again."],
        "android_error_read_devices" => ["ADB 读取设备列表失败，请检查 ADB 服务与设备连接状态。", "ADB 讀取裝置清單失敗，請檢查 ADB 服務與裝置連線狀態。", "ADB could not read the device list. Check the ADB service and device connection."],
        "android_error_device_status" => ["读取 Android 状态失败，请检查设备连接后重试。", "讀取 Android 狀態失敗，請檢查裝置連線後重試。", "Could not read Android status. Check the device connection and try again."],
        "android_connection_connected" => ["已连接", "已連線", "Connected"],
        "android_connection_authorization" => ["等待手机授权", "等待手機授權", "Waiting for phone authorization"],
        "android_connection_offline" => ["设备离线", "裝置離線", "Device offline"],
        "android_connection_missing" => ["设备未连接", "裝置未連線", "Device disconnected"],
        "android_connection_unknown" => ["连接状态未知", "連線狀態未知", "Connection status unknown"],
        "android_device" => ["设备", "裝置", "Device"],
        "android_brand_unknown" => ["未知品牌", "未知品牌", "Unknown brand"],
        "android_model_unknown" => ["未知型号", "未知型號", "Unknown model"],
        "android_unknown" => ["未知", "未知", "Unknown"],
        "android_version" => ["Android", "Android", "Android"],
        "android_build" => ["Build", "Build", "Build"],
        "android_vendor_os" => ["厂商系统", "廠商系統", "Vendor OS"],
        "android_lock_state" => ["锁屏状态", "鎖定狀態", "Lock state"],
        "android_developer_options" => ["开发者选项", "開發人員選項", "Developer options"],
        "android_stay_awake" => ["插电常亮值", "插電保持喚醒值", "Stay-awake value while plugged in"],
        "android_recipe_match" => ["本地配方匹配", "本機配方比對", "Local recipe match"],
        "android_build_match" => ["Build 匹配", "Build 比對", "Build match"],
        "android_implementation" => ["实现状态", "實作狀態", "Implementation"],
        "android_source_steps" => ["来源步骤", "來源步驟", "Source steps"],
        "android_mapped_actions" => ["已映射动作", "已對應動作", "Mapped actions"],
        "android_safe_mode" => ["安全模式", "安全模式", "Safe mode"],
        "android_read_only_note" => [
            "只读状态检查不执行配方或清理。输入拦截状态尚未核实；配方映射数量仅表示静态覆盖，不代表可安全执行。",
            "唯讀狀態檢查不會執行配方或清理。輸入攔截狀態尚未確認；配方對應數量只表示靜態涵蓋範圍，不代表可安全執行。",
            "The read-only status check does not run recipes or cleanup. Input blocking is unverified; mapped recipe counts describe static coverage and do not imply safe execution.",
        ],
        "android_lock_locked" => ["已锁定", "已鎖定", "Locked"],
        "android_lock_unlocked" => ["已解锁", "已解除鎖定", "Unlocked"],
        "android_recipe_exact" => ["型号匹配", "型號相符", "Exact model match"],
        "android_recipe_brand_fallback" => ["同品牌参考", "同品牌參考", "Same-brand reference"],
        "android_recipe_unsupported" => ["不支持", "不支援", "Unsupported"],
        "android_build_unspecified" => ["未指定", "未指定", "Not specified"],
        "android_build_matched" => ["匹配", "相符", "Matched"],
        "android_build_mismatch" => ["不匹配", "不相符", "Mismatch"],
        "android_device_version_unknown" => ["设备版本未知", "裝置版本未知", "Device version unknown"],
        "android_diagnostic_only" => ["仅诊断", "僅供診斷", "Diagnostics only"],
        "android_partially_migrated" => ["部分迁移", "部分移植", "Partially migrated"],
        "android_executable" => ["可执行", "可執行", "Executable"],
        "android_no_matching_recipe" => ["无匹配配方", "沒有相符配方", "No matching recipe"],
        _ => return "Unknown",
    };
    values[index]
}

pub(crate) fn navigation_label(language: Language, label: &str) -> String {
    if let Some(count) = label
        .strip_prefix("Security (")
        .and_then(|value| value.strip_suffix(')'))
    {
        return format!("{} ({count})", text(language, "nav_security"));
    }
    let key = match label {
        "Overview" => "nav_overview",
        "Android help" => "nav_android_help",
        "Android devices" => "nav_android_devices",
        "Applications" => "nav_applications",
        "Software uninstaller" => "nav_software_uninstaller",
        "Context menu" => "nav_context_menu",
        "Windows activation" => "nav_windows_activation",
        "Service manager" => "nav_service_manager",
        "Recovery center" => "nav_recovery_center",
        "Driver manager" => "nav_driver_manager",
        "App debloater" => "nav_app_debloater",
        "Win11 Debloat" => "nav_win11_debloat",
        "Packages" => "nav_packages",
        "Security" => "nav_security",
        "Cleanup" => "nav_cleanup",
        "Monitoring" => "nav_monitoring",
        "Automation" => "nav_automation",
        "Startup items" => "nav_startup",
        "Hosts" => "nav_hosts",
        "Archives" => "nav_archives",
        "Downloads" => "nav_downloads",
        "Screenshots" => "nav_screenshots",
        _ => return label.to_owned(),
    };
    text(language, key).to_owned()
}
