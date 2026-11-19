//! Shared contract and fixed Windows privacy settings catalog for Kudu Privacy Shield.

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum KuduPrivacyCategory {
    Telemetry,
    Ads,
    Search,
    Sync,
    Services,
    Tasks,
    Ai,
    Browser,
    Location,
}

impl KuduPrivacyCategory {
    pub const ALL: [Self; 9] = [
        Self::Telemetry,
        Self::Ads,
        Self::Search,
        Self::Sync,
        Self::Services,
        Self::Tasks,
        Self::Ai,
        Self::Browser,
        Self::Location,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Telemetry => "telemetry",
            Self::Ads => "ads",
            Self::Search => "search",
            Self::Sync => "sync",
            Self::Services => "services",
            Self::Tasks => "tasks",
            Self::Ai => "ai",
            Self::Browser => "browser",
            Self::Location => "location",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Telemetry => "遥测",
            Self::Ads => "广告与建议",
            Self::Search => "搜索",
            Self::Sync => "同步与云端",
            Self::Services => "服务",
            Self::Tasks => "计划任务",
            Self::Ai => "人工智能功能",
            Self::Browser => "浏览器遥测",
            Self::Location => "位置",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacyRegistryRevert {
    DeleteValue,
    SetDword(u32),
    SetString(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacySettingAction {
    RegistryDword {
        key: &'static str,
        name: &'static str,
        enabled_value: u32,
        revert: KuduPrivacyRegistryRevert,
    },
    RegistryString {
        key: &'static str,
        name: &'static str,
        enabled_value: &'static str,
        revert: KuduPrivacyRegistryRevert,
    },
    TaskEnabled {
        path: &'static str,
    },
    ServiceStart {
        name: &'static str,
        /// Overrides the cached prior type when the upstream defines a fixed inverse.
        revert_start: Option<u32>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacyApplicability {
    Always,
    TaskExists,
    ServiceExists,
    BrowserAppPath(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KuduPrivacySettingDefinition {
    pub id: &'static str,
    pub category: KuduPrivacyCategory,
    pub label: &'static str,
    pub description: &'static str,
    pub requires_admin: bool,
    pub depends_on: Option<&'static str>,
    pub action: KuduPrivacySettingAction,
    pub applicability: KuduPrivacyApplicability,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacySetting {
    pub id: &'static str,
    pub category: KuduPrivacyCategory,
    pub label: &'static str,
    pub description: &'static str,
    /// True means the privacy-friendly policy is currently active.
    pub enabled: bool,
    /// False when the resource is absent or there is no safe inverse operation.
    pub reversible: bool,
    /// Set when the current state could not be read; unknown settings are excluded from actions.
    pub scan_error: Option<String>,
    pub requires_admin: bool,
    pub depends_on: Option<&'static str>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduPrivacyShieldState {
    pub settings: Vec<KuduPrivacySetting>,
    pub score: u8,
    pub total: usize,
    pub protected: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyScanProgress {
    pub current: usize,
    pub total: usize,
    pub current_label: &'static str,
    pub category: KuduPrivacyCategory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyApplyError {
    pub id: String,
    pub label: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduPrivacyApplyResult {
    pub succeeded: usize,
    pub failed: usize,
    pub errors: Vec<KuduPrivacyApplyError>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacyOperation {
    Apply,
    Revert,
}

pub const KUDU_PRIVACY_MAX_SETTING_IDS: usize = 1_000;
pub const KUDU_PRIVACY_MAX_SETTING_ID_UNITS: usize = 1_024;

macro_rules! reg {
    ($id:literal, $category:ident, $label:literal, $description:literal, $admin:literal,
     $key:literal, $name:literal, $enabled:literal, $revert:expr) => {
        KuduPrivacySettingDefinition {
            id: $id,
            category: KuduPrivacyCategory::$category,
            label: $label,
            description: $description,
            requires_admin: $admin,
            depends_on: None,
            action: KuduPrivacySettingAction::RegistryDword {
                key: $key,
                name: $name,
                enabled_value: $enabled,
                revert: $revert,
            },
            applicability: KuduPrivacyApplicability::Always,
        }
    };
}

macro_rules! task {
    ($id:literal, $label:literal, $description:literal, $path:literal) => {
        KuduPrivacySettingDefinition {
            id: $id,
            category: KuduPrivacyCategory::Tasks,
            label: $label,
            description: $description,
            requires_admin: true,
            depends_on: None,
            action: KuduPrivacySettingAction::TaskEnabled { path: $path },
            applicability: KuduPrivacyApplicability::TaskExists,
        }
    };
}

macro_rules! service {
    ($id:literal, $label:literal, $description:literal, $name:literal) => {
        KuduPrivacySettingDefinition {
            id: $id,
            category: KuduPrivacyCategory::Services,
            label: $label,
            description: $description,
            requires_admin: true,
            depends_on: None,
            action: KuduPrivacySettingAction::ServiceStart {
                name: $name,
                revert_start: None,
            },
            applicability: KuduPrivacyApplicability::ServiceExists,
        }
    };
}

const DELETE: KuduPrivacyRegistryRevert = KuduPrivacyRegistryRevert::DeleteValue;

/// The fixed catalog is a direct port of the 57 Windows definitions in the frozen Kudu IPC.
pub const KUDU_PRIVACY_SETTINGS: &[KuduPrivacySettingDefinition] = &[
    reg!(
        "telemetry-level",
        Telemetry,
        "Windows 诊断数据",
        "将诊断数据收集限制为最低级别。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        "AllowTelemetry",
        0,
        DELETE
    ),
    reg!(
        "activity-history",
        Telemetry,
        "活动历史记录",
        "停止跟踪并同步应用和文件使用记录。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
        "EnableActivityFeed",
        0,
        DELETE
    ),
    reg!(
        "publish-activity",
        Telemetry,
        "发布用户活动",
        "阻止 Windows 向 Microsoft 发布用户活动。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
        "PublishUserActivities",
        0,
        DELETE
    ),
    reg!(
        "feedback-frequency",
        Telemetry,
        "反馈提示",
        "关闭 Microsoft 定期反馈提示和调查。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Siuf\Rules",
        "NumberOfSIUFInPeriod",
        0,
        DELETE
    ),
    reg!(
        "handwriting-telemetry",
        Telemetry,
        "手写与键入数据",
        "停止向 Microsoft 发送手写和键入数据。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Input\TIPC",
        "Enabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "input-personalization",
        Telemetry,
        "输入个性化",
        "关闭键入和手写个性化数据收集。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Personalization\Settings",
        "AcceptedPrivacyPolicy",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "tailored-experiences",
        Telemetry,
        "个性化体验",
        "阻止 Microsoft 使用诊断数据个性化提示和广告。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Privacy",
        "TailoredExperiencesWithDiagnosticDataEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "app-launch-tracking",
        Telemetry,
        "应用启动跟踪",
        "停止 Windows 跟踪已打开的应用。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        "Start_TrackProgs",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "advertising-id",
        Ads,
        "广告 ID",
        "关闭供应用跟踪使用的唯一广告 ID。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
        "Enabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "suggested-content",
        Ads,
        "设置中的推荐内容",
        "阻止 Microsoft 在设置中显示应用推荐和广告。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "SubscribedContent-338393Enabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "tips-notifications",
        Ads,
        "提示与建议通知",
        "关闭 Windows 技巧、提示和建议通知。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "SubscribedContent-338389Enabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "start-suggestions",
        Ads,
        "开始菜单推荐",
        "关闭开始菜单中的应用推荐。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "SystemPaneSuggestionsEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "lock-screen-spotlight",
        Ads,
        "锁屏聚焦推荐",
        "关闭锁屏上的 Microsoft 聚焦广告和建议。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "RotatingLockScreenEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "silently-installed-apps",
        Ads,
        "自动安装推广应用",
        "阻止 Windows 自动安装推广应用。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "SilentInstalledAppsEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "preinstalled-apps",
        Ads,
        "预装应用推荐",
        "阻止 Windows 显示预装应用推荐。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
        "PreInstalledAppsEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "bing-start-menu",
        Search,
        "开始菜单 Bing 搜索",
        "阻止开始菜单搜索词发送到 Bing。",
        false,
        r"HKCU\SOFTWARE\Policies\Microsoft\Windows\Explorer",
        "DisableSearchBoxSuggestions",
        1,
        DELETE
    ),
    reg!(
        "bing-web-search",
        Search,
        "Bing 网页结果",
        "关闭 Windows 搜索网页结果，仅保留本地搜索。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Search",
        "BingSearchEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "cortana",
        Search,
        "Cortana",
        "关闭 Cortana 及其后台资源使用和数据收集。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search",
        "AllowCortana",
        0,
        DELETE
    ),
    reg!(
        "search-highlights",
        Search,
        "搜索亮点",
        "关闭热门搜索建议和搜索框网页内容。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\SearchSettings",
        "IsDynamicSearchBoxEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "store-search-suggestions",
        Search,
        "Microsoft Store 搜索建议",
        "关闭会向 Microsoft 发送查询的 Store 搜索建议。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\WindowsStore",
        "DisableStoreSearchSuggestions",
        1,
        DELETE
    ),
    reg!(
        "clipboard-sync",
        Sync,
        "剪贴板云同步",
        "阻止剪贴板内容通过云端在设备间同步。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
        "AllowCrossDeviceClipboard",
        0,
        DELETE
    ),
    reg!(
        "clipboard-history",
        Sync,
        "剪贴板历史",
        "关闭保存复制文本和图像的剪贴板历史。",
        false,
        r"HKCU\SOFTWARE\Microsoft\Clipboard",
        "EnableClipboardHistory",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "settings-sync",
        Sync,
        "Windows 设置同步",
        "停止向 Microsoft 帐户同步设置、主题和密码。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\SettingSync",
        "DisableSettingSync",
        2,
        DELETE
    ),
    reg!(
        "find-my-device",
        Sync,
        "查找我的设备",
        "关闭 Microsoft 基于位置的设备跟踪。",
        true,
        r"HKLM\SOFTWARE\Microsoft\MdmCommon\SettingValues",
        "LocationSyncEnabled",
        0,
        KuduPrivacyRegistryRevert::SetDword(1)
    ),
    reg!(
        "copilot",
        Ai,
        "Microsoft Copilot",
        "在 Windows 中关闭 Microsoft Copilot 助手。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot",
        "TurnOffWindowsCopilot",
        1,
        DELETE
    ),
    reg!(
        "windows-recall",
        Ai,
        "Windows Recall",
        "关闭 Recall 屏幕截图记录功能。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI",
        "DisableAIDataAnalysis",
        1,
        DELETE
    ),
    reg!(
        "click-to-do",
        Ai,
        "Click To Do",
        "关闭对屏幕文字和图像的 AI 分析。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI",
        "DisableClickToDo",
        1,
        DELETE
    ),
    service!(
        "ai-service-autostart",
        "AI 服务自动启动",
        "阻止 AI 服务在后台自动启动。",
        "AiHost"
    ),
    reg!(
        "edge-ai-features",
        Ai,
        "Edge Compose AI",
        "关闭 Edge AI 文本撰写和改写功能。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "ComposeInlineEnabled",
        0,
        DELETE
    ),
    reg!(
        "paint-ai",
        Ai,
        "画图 AI 功能",
        "关闭 Microsoft 画图中的 AI 图像生成。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Paint",
        "DisableCocreator",
        1,
        DELETE
    ),
    reg!(
        "notepad-ai",
        Ai,
        "记事本 AI 功能",
        "关闭 Microsoft 记事本中的 AI 文本改写。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\WindowsNotepad",
        "DisableAIFeatures",
        1,
        DELETE
    ),
    service!(
        "service-diagtrack",
        "DiagTrack 服务",
        "关闭 Connected User Experiences and Telemetry 服务。",
        "DiagTrack"
    ),
    service!(
        "service-dmwappush",
        "WAP Push 服务",
        "关闭用于遥测的 WAP Push 消息路由服务。",
        "dmwappushservice"
    ),
    reg!(
        "service-delivery-optimization",
        Services,
        "传递优化",
        "关闭 Windows Update 对等共享上传。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
        "DODownloadMode",
        0,
        DELETE
    ),
    service!(
        "service-mapsbroker",
        "Maps Broker 服务",
        "关闭下载地图管理后台服务。",
        "MapsBroker"
    ),
    task!(
        "task-compatibility-appraiser",
        "兼容性评估器",
        "关闭 Microsoft 兼容性数据遥测任务。",
        r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser"
    ),
    task!(
        "task-program-data-updater",
        "程序数据更新器",
        "关闭后台程序遥测上传任务。",
        r"\Microsoft\Windows\Application Experience\ProgramDataUpdater"
    ),
    task!(
        "task-autochk-proxy",
        "Autochk 代理",
        "关闭 Autochk 代理遥测收集任务。",
        r"\Microsoft\Windows\Autochk\Proxy"
    ),
    task!(
        "task-ceip-consolidator",
        "CEIP 汇总器",
        "关闭客户体验改善计划数据上传任务。",
        r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator"
    ),
    task!(
        "task-usb-ceip",
        "USB CEIP",
        "关闭 USB 设备使用遥测任务。",
        r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip"
    ),
    task!(
        "task-disk-diagnostic",
        "磁盘诊断数据收集器",
        "关闭磁盘诊断数据收集和上传任务。",
        r"\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector"
    ),
    task!(
        "task-feedback-dm",
        "反馈设备管理客户端",
        "关闭反馈设备管理遥测任务。",
        r"\Microsoft\Windows\Feedback\Siuf\DmClient"
    ),
    task!(
        "task-maps-update",
        "地图更新任务",
        "关闭后台自动下载地图数据的任务。",
        r"\Microsoft\Windows\Maps\MapsUpdateTask"
    ),
    task!(
        "task-maps-toast",
        "地图通知任务",
        "关闭地图通知任务。",
        r"\Microsoft\Windows\Maps\MapsToastTask"
    ),
    reg!(
        "edge-metrics",
        Browser,
        "Edge 使用情况报告",
        "停止 Edge 向 Microsoft 发送使用和崩溃指标。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "MetricsReportingEnabled",
        0,
        DELETE
    ),
    reg!(
        "edge-site-info",
        Browser,
        "Edge 网站信息收集",
        "停止 Edge 向 Microsoft 发送网站地址以改进服务。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "SendSiteInfoToImproveServices",
        0,
        DELETE
    ),
    reg!(
        "edge-personalization",
        Browser,
        "Edge 个性化报告",
        "停止 Edge 发送浏览历史用于广告个性化。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "PersonalizationReportingEnabled",
        0,
        DELETE
    ),
    reg!(
        "edge-copilot-cdp",
        Browser,
        "Edge Copilot 页面访问",
        "阻止 Copilot 通过 DevTools Protocol 读取网页内容。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "CopilotCDPPageContext",
        0,
        DELETE
    ),
    reg!(
        "edge-copilot-page",
        Browser,
        "Edge Copilot 页面上下文",
        "阻止 Copilot 访问页面上下文进行内容分析。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "CopilotPageContext",
        0,
        DELETE
    ),
    reg!(
        "edge-discover",
        Browser,
        "Edge Discover 页面扫描",
        "阻止 Discover 功能扫描网页内容。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "DiscoverPageContextEnabled",
        0,
        DELETE
    ),
    reg!(
        "edge-sidebar",
        Browser,
        "Edge 侧边栏",
        "关闭 Edge 侧边栏及其后台数据收集。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "HubsSidebarEnabled",
        0,
        DELETE
    ),
    reg!(
        "edge-shopping",
        Browser,
        "Edge 购物助手",
        "关闭 Edge 购物比价跟踪功能。",
        true,
        r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        "EdgeShoppingAssistantEnabled",
        0,
        DELETE
    ),
    KuduPrivacySettingDefinition {
        applicability: KuduPrivacyApplicability::BrowserAppPath(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe",
        ),
        ..reg!(
            "chrome-metrics",
            Browser,
            "Chrome 使用情况报告",
            "停止 Chrome 向 Google 发送使用和崩溃指标。",
            true,
            r"HKLM\SOFTWARE\Policies\Google\Chrome",
            "MetricsReportingEnabled",
            0,
            DELETE
        )
    },
    KuduPrivacySettingDefinition {
        applicability: KuduPrivacyApplicability::BrowserAppPath(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe",
        ),
        ..reg!(
            "chrome-feedback",
            Browser,
            "Chrome 用户反馈",
            "阻止 Chrome 收集并发送用户反馈数据。",
            true,
            r"HKLM\SOFTWARE\Policies\Google\Chrome",
            "UserFeedbackAllowed",
            0,
            DELETE
        )
    },
    KuduPrivacySettingDefinition {
        applicability: KuduPrivacyApplicability::BrowserAppPath(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe",
        ),
        ..reg!(
            "chrome-extended-reporting",
            Browser,
            "Chrome 增强型安全浏览报告",
            "停止 Chrome 向 Google 发送扩展网址和下载报告。",
            true,
            r"HKLM\SOFTWARE\Policies\Google\Chrome",
            "SafeBrowsingExtendedReportingEnabled",
            0,
            DELETE
        )
    },
    KuduPrivacySettingDefinition {
        applicability: KuduPrivacyApplicability::BrowserAppPath(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe",
        ),
        ..reg!(
            "firefox-telemetry",
            Browser,
            "Firefox 遥测",
            "关闭 Firefox 遥测数据收集和上传。",
            true,
            r"HKLM\SOFTWARE\Policies\Mozilla\Firefox",
            "DisableTelemetry",
            1,
            DELETE
        )
    },
    KuduPrivacySettingDefinition {
        applicability: KuduPrivacyApplicability::BrowserAppPath(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe",
        ),
        ..reg!(
            "firefox-default-agent",
            Browser,
            "Firefox 默认浏览器代理",
            "关闭报告浏览器使用情况的后台代理。",
            true,
            r"HKLM\SOFTWARE\Policies\Mozilla\Firefox",
            "DisableDefaultBrowserAgent",
            1,
            DELETE
        )
    },
];

/// Fixed WinUtil privacy definition migrated from `WPFTweaksLocation`.
/// The upstream source is pinned separately; these definitions are not part of Kudu's 57-item list.
pub const WINUTIL_PRIVACY_SETTINGS: &[KuduPrivacySettingDefinition] = &[
    KuduPrivacySettingDefinition {
        id: "winutil-location-service",
        category: KuduPrivacyCategory::Location,
        label: "位置服务",
        description: "禁用 Windows 定位服务；按 WinUtil 撤销语义恢复为手动启动。",
        requires_admin: true,
        depends_on: None,
        action: KuduPrivacySettingAction::ServiceStart {
            name: "lfsvc",
            revert_start: Some(3),
        },
        applicability: KuduPrivacyApplicability::ServiceExists,
    },
    KuduPrivacySettingDefinition {
        id: "winutil-location-consent",
        category: KuduPrivacyCategory::Location,
        label: "应用位置权限",
        description: "将 Windows 位置权限设为拒绝；按 WinUtil 撤销语义恢复为允许。",
        requires_admin: true,
        depends_on: None,
        action: KuduPrivacySettingAction::RegistryString {
            key: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location",
            name: "Value",
            enabled_value: "Deny",
            revert: KuduPrivacyRegistryRevert::SetString("Allow"),
        },
        applicability: KuduPrivacyApplicability::Always,
    },
    KuduPrivacySettingDefinition {
        id: "winutil-location-sensor",
        category: KuduPrivacyCategory::Location,
        label: "定位传感器权限",
        description: "关闭 Windows 定位传感器权限；按 WinUtil 撤销语义恢复为启用。",
        requires_admin: true,
        depends_on: None,
        action: KuduPrivacySettingAction::RegistryDword {
            key: r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Sensor\Overrides\{BFA794E4-F964-4FDB-90F6-51056BFE4B44}",
            name: "SensorPermissionState",
            enabled_value: 0,
            revert: KuduPrivacyRegistryRevert::SetDword(1),
        },
        applicability: KuduPrivacyApplicability::Always,
    },
    KuduPrivacySettingDefinition {
        id: "winutil-location-maps-update",
        category: KuduPrivacyCategory::Location,
        label: "离线地图自动更新",
        description: "关闭 Windows 地图自动更新；按 WinUtil 撤销语义恢复为启用。",
        requires_admin: true,
        depends_on: None,
        action: KuduPrivacySettingAction::RegistryDword {
            key: r"HKLM\SYSTEM\Maps",
            name: "AutoUpdateEnabled",
            enabled_value: 0,
            revert: KuduPrivacyRegistryRevert::SetDword(1),
        },
        applicability: KuduPrivacyApplicability::Always,
    },
];

pub fn all_windows_privacy_settings() -> impl Iterator<Item = &'static KuduPrivacySettingDefinition>
{
    KUDU_PRIVACY_SETTINGS
        .iter()
        .chain(WINUTIL_PRIVACY_SETTINGS.iter())
}

pub fn find_windows_privacy_setting(id: &str) -> Option<&'static KuduPrivacySettingDefinition> {
    all_windows_privacy_settings().find(|setting| setting.id == id)
}

pub trait KuduPrivacyShieldProvider: Send + Sync {
    fn scan(
        &self,
        on_progress: &mut dyn FnMut(KuduPrivacyScanProgress),
    ) -> Result<KuduPrivacyShieldState, String>;
    fn apply(&self, ids: &[String]) -> KuduPrivacyApplyResult;
    fn revert(&self, ids: &[String]) -> KuduPrivacyApplyResult;
}

pub fn validate_kudu_privacy_ids(ids: &[String]) -> bool {
    ids.len() <= KUDU_PRIVACY_MAX_SETTING_IDS
        && ids
            .iter()
            .all(|id| id.encode_utf16().count() <= KUDU_PRIVACY_MAX_SETTING_ID_UNITS)
}

pub fn build_kudu_privacy_state(settings: Vec<KuduPrivacySetting>) -> KuduPrivacyShieldState {
    let total = settings.len();
    let known_total = settings
        .iter()
        .filter(|setting| setting.scan_error.is_none())
        .count();
    let protected = settings
        .iter()
        .filter(|setting| setting.scan_error.is_none() && setting.enabled)
        .count();
    let score = ((protected * 100 + known_total / 2)
        .checked_div(known_total)
        .unwrap_or(0)
        .min(100)) as u8;
    KuduPrivacyShieldState {
        settings,
        score,
        total,
        protected,
    }
}

pub fn build_kudu_privacy_setting(
    definition: &KuduPrivacySettingDefinition,
    enabled: bool,
    applicable: bool,
) -> KuduPrivacySetting {
    KuduPrivacySetting {
        id: definition.id,
        category: definition.category,
        label: definition.label,
        description: definition.description,
        enabled,
        reversible: applicable,
        scan_error: None,
        requires_admin: definition.requires_admin,
        depends_on: definition.depends_on,
    }
}

pub fn build_unknown_kudu_privacy_setting(
    definition: &KuduPrivacySettingDefinition,
    error: String,
) -> KuduPrivacySetting {
    KuduPrivacySetting {
        id: definition.id,
        category: definition.category,
        label: definition.label,
        description: definition.description,
        enabled: false,
        reversible: false,
        scan_error: Some(error),
        requires_admin: definition.requires_admin,
        depends_on: definition.depends_on,
    }
}

pub fn selected_unprotected_ids(state: &KuduPrivacyShieldState) -> Vec<String> {
    state
        .settings
        .iter()
        .filter(|setting| setting.scan_error.is_none() && !setting.enabled)
        .map(|setting| setting.id.to_owned())
        .collect()
}

pub fn category_unprotected_ids(
    state: &KuduPrivacyShieldState,
    category: KuduPrivacyCategory,
) -> Vec<String> {
    state
        .settings
        .iter()
        .filter(|setting| {
            setting.category == category && setting.scan_error.is_none() && !setting.enabled
        })
        .map(|setting| setting.id.to_owned())
        .collect()
}

/// Applies per-ID IPC validation and preserves the frozen handler's unknown-ID semantics.
pub fn run_kudu_privacy_operation<F>(
    ids: &[String],
    operation: KuduPrivacyOperation,
    mut execute: F,
) -> KuduPrivacyApplyResult
where
    F: FnMut(&KuduPrivacySettingDefinition, KuduPrivacyOperation) -> Result<(), String>,
{
    if !validate_kudu_privacy_ids(ids) {
        return KuduPrivacyApplyResult::default();
    }
    let mut result = KuduPrivacyApplyResult::default();
    for id in ids {
        let Some(definition) = find_windows_privacy_setting(id) else {
            if operation == KuduPrivacyOperation::Revert {
                result.failed += 1;
                result.errors.push(KuduPrivacyApplyError {
                    id: id.clone(),
                    label: id.clone(),
                    reason: "不支持恢复此隐私设置。".to_owned(),
                });
            }
            continue;
        };
        match execute(definition, operation) {
            Ok(()) => result.succeeded += 1,
            Err(reason) => {
                result.failed += 1;
                result.errors.push(KuduPrivacyApplyError {
                    id: definition.id.to_owned(),
                    label: definition.label.to_owned(),
                    reason,
                });
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn fixed_catalog_matches_the_frozen_windows_contract() {
        assert_eq!(KUDU_PRIVACY_SETTINGS.len(), 57);
        let ids = KUDU_PRIVACY_SETTINGS
            .iter()
            .map(|setting| setting.id)
            .collect::<HashSet<_>>();
        assert_eq!(ids.len(), KUDU_PRIVACY_SETTINGS.len());
        assert!(KUDU_PRIVACY_SETTINGS
            .iter()
            .all(|setting| setting.depends_on.is_none()));
        assert_eq!(
            KUDU_PRIVACY_SETTINGS
                .iter()
                .filter(|setting| setting.category == KuduPrivacyCategory::Browser)
                .count(),
            13
        );
    }

    #[test]
    fn privacy_score_rounds_like_javascript_and_counts_missing_as_protected_when_reported_so() {
        let mut settings = KUDU_PRIVACY_SETTINGS
            .iter()
            .take(3)
            .map(|definition| KuduPrivacySetting {
                id: definition.id,
                category: definition.category,
                label: definition.label,
                description: definition.description,
                enabled: false,
                reversible: true,
                scan_error: None,
                requires_admin: definition.requires_admin,
                depends_on: definition.depends_on,
            })
            .collect::<Vec<_>>();
        settings[0].enabled = true;
        let state = build_kudu_privacy_state(settings);
        assert_eq!(state.total, 3);
        assert_eq!(state.protected, 1);
        assert_eq!(state.score, 33);
        assert_eq!(
            selected_unprotected_ids(&state),
            vec!["activity-history", "publish-activity"]
        );
    }

    #[test]
    fn empty_privacy_state_has_zero_score() {
        let state = build_kudu_privacy_state(Vec::new());
        assert_eq!(state.score, 0);
        assert_eq!(state.total, 0);
        assert_eq!(state.protected, 0);
    }

    #[test]
    fn scan_errors_remain_unknown_and_are_excluded_from_scores_and_actions() {
        let definitions = &KUDU_PRIVACY_SETTINGS[..3];
        let settings = vec![
            build_kudu_privacy_setting(&definitions[0], true, true),
            build_unknown_kudu_privacy_setting(&definitions[1], "access denied".to_owned()),
            build_kudu_privacy_setting(&definitions[2], false, false),
        ];
        let state = build_kudu_privacy_state(settings);

        assert_eq!(state.total, 3);
        assert_eq!(state.protected, 1);
        assert_eq!(state.score, 50);
        assert_eq!(
            selected_unprotected_ids(&state),
            vec![definitions[2].id.to_owned()]
        );
        assert_eq!(
            category_unprotected_ids(&state, KuduPrivacyCategory::Telemetry),
            vec![definitions[2].id.to_owned()]
        );
        assert_eq!(
            state.settings[1].scan_error.as_deref(),
            Some("access denied")
        );
    }

    #[test]
    fn operation_contract_skips_unknown_apply_ids_but_reports_unknown_reverts_and_keeps_duplicates()
    {
        let ids = vec![
            "missing".to_owned(),
            "telemetry-level".to_owned(),
            "telemetry-level".to_owned(),
        ];
        let mut calls = Vec::new();
        let applied = run_kudu_privacy_operation(&ids, KuduPrivacyOperation::Apply, |item, op| {
            calls.push((item.id, op));
            Ok(())
        });
        assert_eq!(applied.succeeded, 2);
        assert_eq!(applied.failed, 0);
        assert_eq!(calls.len(), 2);

        let reverted =
            run_kudu_privacy_operation(&ids[..1], KuduPrivacyOperation::Revert, |_, _| {
                panic!("unknown IDs must not reach the platform provider")
            });
        assert_eq!(reverted.succeeded, 0);
        assert_eq!(reverted.failed, 1);
        assert_eq!(reverted.errors[0].reason, "不支持恢复此隐私设置。");
    }

    #[test]
    fn invalid_string_arrays_fail_closed_without_invoking_platform_operations() {
        let too_many = vec![String::new(); KUDU_PRIVACY_MAX_SETTING_IDS + 1];
        let result = run_kudu_privacy_operation(&too_many, KuduPrivacyOperation::Apply, |_, _| {
            panic!("invalid request must not reach the platform provider")
        });
        assert_eq!(result, KuduPrivacyApplyResult::default());

        let too_long = vec!["x".repeat(KUDU_PRIVACY_MAX_SETTING_ID_UNITS + 1)];
        let result = run_kudu_privacy_operation(&too_long, KuduPrivacyOperation::Revert, |_, _| {
            panic!("invalid request must not reach the platform provider")
        });
        assert_eq!(result, KuduPrivacyApplyResult::default());
    }

    #[test]
    fn category_selection_only_returns_unprotected_settings() {
        let mut settings = KUDU_PRIVACY_SETTINGS
            .iter()
            .filter(|definition| definition.category == KuduPrivacyCategory::Telemetry)
            .map(|definition| KuduPrivacySetting {
                id: definition.id,
                category: definition.category,
                label: definition.label,
                description: definition.description,
                enabled: definition.id == "telemetry-level",
                reversible: true,
                scan_error: None,
                requires_admin: definition.requires_admin,
                depends_on: None,
            })
            .collect::<Vec<_>>();
        settings.extend(
            KUDU_PRIVACY_SETTINGS
                .iter()
                .filter(|definition| definition.category == KuduPrivacyCategory::Ads)
                .map(|definition| KuduPrivacySetting {
                    id: definition.id,
                    category: definition.category,
                    label: definition.label,
                    description: definition.description,
                    enabled: false,
                    reversible: true,
                    scan_error: None,
                    requires_admin: definition.requires_admin,
                    depends_on: None,
                }),
        );
        let state = build_kudu_privacy_state(settings);
        let ids = category_unprotected_ids(&state, KuduPrivacyCategory::Telemetry);
        assert_eq!(ids.len(), 7);
        assert!(!ids.contains(&"telemetry-level".to_owned()));
    }

    #[test]
    fn missing_windows_resource_stays_unprotected_and_non_reversible() {
        let definition = KUDU_PRIVACY_SETTINGS
            .iter()
            .find(|setting| setting.id == "task-maps-update")
            .expect("frozen task definition");
        let setting = build_kudu_privacy_setting(definition, false, false);
        let state = build_kudu_privacy_state(vec![setting.clone()]);
        assert!(!setting.enabled);
        assert!(!setting.reversible);
        assert_eq!(state.protected, 0);
        assert_eq!(state.score, 0);
    }
}
