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
