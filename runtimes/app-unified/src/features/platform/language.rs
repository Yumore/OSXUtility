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
        "refresh_dashboard_counts" => ["刷新统计", "重新整理統計", "Refresh counters"],
        "dashboard_activity" => ["使用统计", "使用統計", "Activity"],
        "loading_dashboard_counts" => ["正在加载…", "正在載入…", "Loading…"],
        "startup_attention" => ["需关注的启动项", "需留意的啟動項目", "Startup items needing attention"],
        "lifetime_items_cleaned" => ["累计清理项目", "累計清理項目", "Lifetime items cleaned"],
        "lifetime_space_saved" => ["累计释放空间", "累計釋放空間", "Lifetime space saved"],
        "lifetime_scans" => ["累计清理扫描", "累計清理掃描", "Lifetime cleanup scans"],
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
        "android_help_title" => ["Android 使用指引", "Android 使用指南", "Android help guide"],
        "android_help_disclaimer" => [
            "帮助内容和人工设置建议均从本地文件读取；本页不会连接 Android 设备或自动修改手机设置。",
            "說明內容和人工設定建議均從本機檔案讀取；本頁不會連線至 Android 裝置或自動變更手機設定。",
            "Help content and manual setup guidance are read from local files. This page does not connect to an Android device or change phone settings automatically.",
        ],
        "android_connection_guide_title" => ["首次连接：开发者选项与 USB 调试", "首次連線：開發人員選項與 USB 偵錯", "First connection: Developer options and USB debugging"],
        "android_connection_guide_note" => [
            "以下是常见菜单路径示例；不同品牌、系统版本可能改名或移动入口。请在手机上手动操作，应用不会自动打开设置或替你确认授权。",
            "以下是常見選單路徑範例；不同品牌、系統版本可能更名或移動入口。請在手機上手動操作，應用程式不會自動開啟設定或代你確認授權。",
            "These are common menu-path examples; names and locations vary by brand and OS version. Make changes on the phone yourself. The app will not open Settings or approve authorization for you.",
        ],
        "android_enable_developer_mode" => ["1. 在手机上启用开发者模式", "1. 在手機上啟用開發人員模式", "1. Enable Developer mode on the phone"],
        "android_developer_mode_steps" => [
            "先到设置中的“关于手机/关于本机”或品牌对应的版本信息页，再连续点按版本项 7 次。系统要求时输入手机锁屏密码；看到已进入开发者模式提示后继续。",
            "先前往設定中的「關於手機／關於本機」或品牌對應的版本資訊頁，再連續點按版本項目 7 次。系統要求時輸入手機鎖定密碼；看到已進入開發人員模式的提示後再繼續。",
            "Open About phone/about device, or the brand's version-information page, then tap the version entry seven times. Enter the phone lock-screen passcode if asked. Continue only after the phone confirms Developer mode is enabled.",
        ],
        "android_developer_mode_paths" => [
            "常见入口：OPPO / 一加 / realme：设置 → 关于本机 → 版本信息，点“版本号”；小米 / Redmi：设置 → 我的设备 → 全部参数与信息，点“OS 版本”；vivo / iQOO：设置 → 系统管理与升级 → 版本信息，点“软件版本号”；荣耀 / 华为：设置 → 关于手机，点“版本号”。",
            "常見入口：OPPO / 一加 / realme：設定 → 關於本機 → 版本資訊，點選「版本號」；小米 / Redmi：設定 → 我的裝置 → 全部參數與資訊，點選「OS 版本」；vivo / iQOO：設定 → 系統管理與升級 → 版本資訊，點選「軟體版本號」；榮耀 / 華為：設定 → 關於手機，點選「版本號」。",
            "Common paths: OPPO / OnePlus / realme: Settings → About device → Version information, tap Build number; Xiaomi / Redmi: Settings → My device → All specifications, tap OS version; vivo / iQOO: Settings → System management and upgrade → Version information, tap Software version; Honor / Huawei: Settings → About phone, tap Build number.",
        ],
        "android_enable_usb_debugging" => ["2. 找到开发者选项并开启 USB 调试", "2. 找到開發人員選項並開啟 USB 偵錯", "2. Find Developer options and enable USB debugging"],
        "android_usb_debugging_steps" => [
            "回到设置，优先使用顶部搜索查找“开发者选项”。常见位置包括：OPPO / 一加 / realme 的“系统与更新”、小米 / Redmi 的“更多设置”、vivo / iQOO 的“系统管理与升级”、荣耀 / 华为的“系统和更新”。打开页面顶部的开发者选项总开关，再在“调试”区域开启“USB 调试”。",
            "返回設定，優先使用頂端搜尋尋找「開發人員選項」。常見位置包括：OPPO / 一加 / realme 的「系統與更新」、小米 / Redmi 的「更多設定」、vivo / iQOO 的「系統管理與升級」、榮耀 / 華為的「系統和更新」。開啟頁面頂端的開發人員選項總開關，再於「偵錯」區域開啟「USB 偵錯」。",
            "Return to Settings and search for Developer options. Common locations include System & updates on OPPO / OnePlus / realme, Additional settings on Xiaomi / Redmi, System management & upgrade on vivo / iQOO, and System & updates on Honor / Huawei. Turn on the main Developer options switch, then enable USB debugging in the Debugging section.",
        ],
        "android_usb_debugging_extra" => [
            "部分小米 / Redmi 系统在需要电脑点击手机界面时还要求开启“USB 调试（安全设置）”；是否可用和所需条件随系统版本而异。只在确有需要且理解权限影响时开启。",
            "部分小米 / Redmi 系統在需要由電腦點按手機介面時，還要求開啟「USB 偵錯（安全設定）」；是否提供及所需條件會因系統版本而異。只有在確有需要且了解權限影響時才開啟。",
            "Some Xiaomi / Redmi versions also require USB debugging (Security settings) when a computer must interact with the phone UI. Availability and requirements vary by OS version. Enable it only when necessary and when you understand the permission implications.",
        ],
        "android_connect_and_authorize" => ["3. 用数据线连接并在手机上授权", "3. 使用傳輸線連接並在手機上授權", "3. Connect with a cable and authorize on the phone"],
        "android_connect_steps" => [
            "使用支持数据传输的数据线。手机通知栏出现 USB 用途时可选“传输文件”；如果弹出“允许 USB 调试吗？”，请先确认这是你信任的电脑，再在手机弹窗上点“允许”。“始终允许使用这台计算机”只适用于自己的可信电脑。授权弹窗必须由你在手机上确认。",
            "使用支援資料傳輸的傳輸線。手機通知列出現 USB 用途時，可選擇「檔案傳輸」；若出現「允許 USB 偵錯嗎？」提示，請先確認這是你信任的電腦，再於手機提示中點選「允許」。「一律允許這部電腦」只適用於你自己的可信任電腦。授權提示必須由你在手機上確認。",
            "Use a cable that supports data transfer. If the phone offers USB modes in its notification shade, choose File transfer. If “Allow USB debugging?” appears, first confirm that you trust this computer, then tap Allow on the phone. “Always allow from this computer” is only for your own trusted computer. You must approve the prompt on the phone yourself.",
        ],
        "android_check_connection" => ["4. 回到 AntiDefender 检查连接", "4. 返回 AntiDefender 檢查連線", "4. Return to AntiDefender and check the connection"],
        "android_check_connection_steps" => [
            "进入“安卓清理”页，在“ADB 与设备”区域点击“重新检查”。如果有多台设备，请手动选择目标；未授权或不可用的设备不能执行清理与设置变更。若本机没有 ADB，按页面确认项安装固定版本的 Google 官方 Platform-Tools。",
            "進入「Android 清理」頁面，在「ADB 與裝置」區域點選「重新檢查」。若有多部裝置，請手動選取目標；未授權或無法使用的裝置不能執行清理或變更設定。若本機沒有 ADB，請依頁面確認項目安裝固定版本的 Google 官方 Platform-Tools。",
            "Open the Android cleanup page and select Recheck in the ADB & devices section. If several devices are connected, select the target manually. Unauthorized or unavailable devices cannot be used for cleanup or settings changes. If ADB is not installed, follow the page's confirmation steps to install the fixed Google Platform-Tools version.",
        ],
        "android_authorization_troubleshooting" => [
            "若显示设备未授权，解锁手机并查看授权弹窗；没有弹窗时可拔插数据线，或在手机开发者选项中撤销 USB 调试授权后重新连接。不要接受陌生电脑的授权请求。",
            "若顯示裝置未授權，請解鎖手機並查看授權提示；若沒有提示，可重新插拔傳輸線，或在手機的開發人員選項中撤銷 USB 偵錯授權後再重新連線。不要接受不明電腦的授權要求。",
            "If the device is unauthorized, unlock the phone and check for an authorization prompt. If none appears, reconnect the cable or revoke USB debugging authorizations in Developer options and reconnect. Do not approve requests from unfamiliar computers.",
        ],
        "android_disable_debugging" => ["使用后关闭调试", "使用後關閉偵錯", "Turn off debugging when finished"],
        "android_disable_debugging_note" => [
            "结束操作后，建议在手机开发者选项中关闭 USB 调试和开发者选项。关闭它们不会撤销已完成的手机设置变更。",
            "操作完成後，建議在手機的開發人員選項中關閉 USB 偵錯和開發人員模式。關閉這些選項不會復原已完成的手機設定變更。",
            "When you are done, consider turning off USB debugging and Developer options on the phone. Turning them off does not undo phone settings you already changed.",
        ],
        "android_local_prompt_title" => ["Android 设置人工指引模板", "Android 設定人工指引模板", "Human-guided Android Settings prompt"],
        "android_local_prompt_note" => [
            "这是本地文本模板，不会读取手机、联网或自动发送。分享前请移除设备标识和其他个人信息。",
            "這是本機文字範本，不會讀取手機、連網或自動傳送。分享前請移除裝置識別資訊和其他個人資料。",
            "This local text template does not read the phone, access the network, or send anything automatically. Remove device identifiers and other personal information before sharing.",
        ],
        "android_prompt_invalid" => ["本地模板格式无法识别。", "無法辨識本機範本格式。", "The local prompt format could not be recognized."],
        "android_copy_prompt" => ["复制模板到剪贴板", "複製範本到剪貼簿", "Copy prompt to clipboard"],
        "android_copy_prompt_note" => [
            "只有点击复制后，模板才会写入本机剪贴板；应用不会将其发送到任何服务。",
            "只有點選複製後，範本才會寫入本機剪貼簿；應用程式不會將其傳送至任何服務。",
            "The prompt is copied to the local clipboard only when you click Copy. The app does not send it to any service.",
        ],
        "android_feedback_title" => ["反馈与问题报告", "意見回饋與問題回報", "Feedback and issue reports"],
        "android_feedback_note" => [
            "仅提供 GitHub 问题模板入口；应用不会自动填入、复制或提交内容，也不会附加设备信息或日志。",
            "此處只提供 GitHub 問題範本入口；應用程式不會自動填入、複製或提交內容，也不會附加裝置資訊或記錄。",
            "This is only a link to a GitHub issue template. The app does not fill in, copy, or submit content automatically and does not attach device information or logs.",
        ],
        "android_open_issue_template" => ["打开 AndroidAdCleaner GitHub 问题模板", "開啟 AndroidAdCleaner GitHub 問題範本", "Open the AndroidAdCleaner GitHub issue template"],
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
