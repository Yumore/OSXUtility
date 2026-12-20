use app_core::android_adaptation::{
    android_adaptation_tsv_sha256, generate_android_recipe_draft,
    generate_android_recipe_draft_from_tsv, normalize_brand_family,
    parse_android_adaptation_pick_titles, summarize_android_adaptation_tsv_with_picks,
    validate_android_recipe_draft, AndroidAdaptationTsvDraftBindings, AndroidAdaptationTsvSummary,
    AndroidExplorationReport, AndroidRecipeDiagnosticSeverity, AndroidToggleSelection,
    ANDROID_ADAPTATION_PICK_MAX_BYTES, ANDROID_ADAPTATION_PICK_MAX_ROWS,
    ANDROID_ADAPTATION_TSV_MAX_BYTES,
};
use app_core::android_app_update::{
    AndroidAppUpdateStatus, ANDROID_APP_RELEASE_PAGE, ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION,
};
use app_core::android_backup::{AndroidBackupAvailability, AndroidBackupEntry};
use app_core::android_cleanup::{
    AndroidCleanupComponent, AndroidCleanupComponentKind, AndroidCleanupPlan, AndroidObservedState,
};
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_diagnostics::{
    AndroidDeviceLockState, AndroidInputInjectionStatus, MAX_ANDROID_UI_SCAN_PAGES,
};
use app_core::android_finalize::{
    AndroidUsbDebuggingShutdownState, ANDROID_DEV_OFF_CONFIRMATION, ANDROID_FINISH_CONFIRMATION,
    ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
};
use app_core::android_notification_channels::{
    AndroidNotificationChannelObservedState, AndroidNotificationChannelVerificationRequest,
    ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
};
use app_core::android_page_identity::{AndroidPageIdentityExpectation, AndroidPageIdentityOutcome};
use app_core::android_quickapps::{
    AndroidQuickAppHandlerRecognition, ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
};
use app_core::android_recipe_runner::AndroidRecipeCoverageReport;
use app_core::android_status::{
    AndroidStatusBuildMatch, AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch,
    AndroidStatusUnconfirmedField,
};
use app_core::android_window_identity::AndroidWindowOwnerObservation;
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdaptationExplorationReport, AndroidAdaptationExplorer, AndroidAdbProvider,
    AndroidAppVersionChecker, AndroidBackupProvider, AndroidBackupRequest, AndroidCleanupScanner,
    AndroidDeviceSession, AndroidDiagnosticsProvider, AndroidFinalizeProvider,
    AndroidModelExplorer, AndroidNotificationChannelScanner, AndroidPageIdentityProvider,
    AndroidPlatformToolsInstaller, AndroidQuickAppServiceProvider, AndroidRecipeCatalogProvider,
    AndroidStatusSnapshotProvider, AndroidWindowIdentityProvider,
};
use app_platform_windows::{WindowsAndroidAdaptationDraftStore, WindowsAndroidBackupStore};
use std::collections::{HashMap, HashSet};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

const MAX_ADAPTATION_PICK_FILES: usize = 8;
const MAX_ADAPTATION_PICK_TOTAL_BYTES: usize = 1024 * 1024;
const ANDROID_CLEANUP_CONFIRMATION: &str = "我已查看预览，确认执行 Android 组件变更。";
const ANDROID_LEGACY_CLEANUP_CONFIRMATION: &str =
    "我确认旧版 suspended.txt 属于当前连接的手机，并确认按预览恢复（MSA 不变）。";
const ANDROID_BACKUP_CREATE_CONFIRMATION: &str =
    "我已查看 Android 状态快照范围，确认写入本机备份。";
const ANDROID_BACKUP_DELETE_CONFIRMATION: &str =
    "我已核对本机备份，确认永久删除所选 Android 状态记录。";
const ANDROID_PLATFORM_TOOLS_INSTALL_CONFIRMATION: &str =
    "我已查看 Platform-Tools 安装预览，确认下载并安装固定版本。";
const MAX_DRAFT_REPORT_INPUT_BYTES: usize = 1024 * 1024;
const MAX_DRAFT_SELECTION_INPUT_BYTES: usize = 128 * 1024;
const MAX_EXPLORATION_REPORT_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_NOTIFICATION_CHANNEL_EXPORT_BYTES: usize = 4 * 1024 * 1024;
const MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES: usize = 1024 * 1024;
const ANDROID_PACKAGE_POLICY: &str =
    include_str!("../../../../../configs/android-cleanad/package-policy.json");
static ANDROID_CANCELLATION: OnceLock<CancellationToken> = OnceLock::new();

#[derive(Clone, Copy, Eq, PartialEq)]
enum NotificationChannelExportFormat {
    Json,
    Tsv,
}

pub fn handle(args: &[String]) -> Option<Result<(), (u8, String)>> {
    if !args
        .first()
        .is_some_and(|command| command.eq_ignore_ascii_case("android"))
    {
        return None;
    }
    if args.len() == 1
        || args.get(1).is_some_and(|argument| {
            argument.eq_ignore_ascii_case("-h") || argument.eq_ignore_ascii_case("--help")
        })
    {
        return Some(run(&args[1..]));
    }
    let cancellation = if let Some(cancellation) = ANDROID_CANCELLATION.get() {
        cancellation.clone()
    } else {
        let cancellation = CancellationToken::default();
        if let Err(error) = crate::software_update_cancel::install_console_cancellation_handler(
            cancellation.clone(),
        ) {
            return Some(Err((
                1,
                format!("无法初始化 Android CLI 取消处理：{error}"),
            )));
        }
        let _ = ANDROID_CANCELLATION.set(cancellation.clone());
        cancellation
    };
    let result = run(&args[1..]);
    Some(if cancellation.is_cancelled() {
        cancelled_result(
            result,
            args.get(1)
                .is_some_and(|argument| argument.eq_ignore_ascii_case("platform-tools"))
                && args
                    .get(2)
                    .is_some_and(|argument| argument.eq_ignore_ascii_case("install")),
        )
    } else {
        result
    })
}

fn cancelled_result(
    result: Result<(), (u8, String)>,
    platform_tools_install: bool,
) -> Result<(), (u8, String)> {
    let detail = match result {
        Ok(()) => None,
        Err((_, message)) => Some(message),
    };
    let message = match (platform_tools_install, detail) {
        (true, Some(detail)) => {
            format!("Platform-Tools 安装已取消；请检查本机安装目录状态。原始错误：{detail}")
        }
        (true, None) => {
            "Platform-Tools 安装已取消；安装结果未确认，请检查本机安装目录状态。".to_owned()
        }
        (false, Some(detail)) => format!(
            "Android 命令已取消；操作结果可能部分完成，请检查设备状态和本机备份。原始错误：{detail}"
        ),
        (false, None) => {
            "Android 命令已取消；操作结果未确认，请检查设备状态和本机备份。".to_owned()
        }
    };
    Err((130, message))
}

fn cancellation_token() -> CancellationToken {
    ANDROID_CANCELLATION.get().cloned().unwrap_or_default()
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let Some(command) = args.first() else {
        println!("{}", usage());
        return Ok(());
    };
    let command = command.to_ascii_lowercase();
    if command == "-h" || command == "--help" {
        println!("{}", usage());
        return Ok(());
    }
    match command.as_str() {
        "devices" => run_devices(&args[1..]),
        "components" => run_components(&args[1..]),
        "channels" => run_channels_command(&args[1..]),
        "check" => run_check(&args[1..]),
        "window-observe" => run_window_observe(&args[1..]),
        "page-check" => run_page_check(&args[1..]),
        "ui-check" => run_ui_check(&args[1..]),
        "ui-list" => run_ui_list(&args[1..]),
        "ui-scan" => run_ui_scan(&args[1..]),
        "status-json" => run_status_json(&args[1..]),
        "upstream-version-check" => run_upstream_version_check(&args[1..]),
        "platform-tools" => run_platform_tools(&args[1..]),
        "recipe-coverage" => run_recipe_coverage(&args[1..]),
        "explore" => run_explore(&args[1..]),
        "adapt" => run_adapt(&args[1..]),
        "backup" => run_backup(&args[1..]),
        "finalize" => run_finalize(&args[1..]),
        "quickapp" => run_quick_app(&args[1..]),
        "cleanup" => run_cleanup(&args[1..]),
        _ => Err((2, usage())),
    }
}

fn run_platform_tools(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    if !action.eq_ignore_ascii_case("install") {
        return Err((2, usage()));
    }
    let options = parse_options(&args[1..], &["--confirm"])?;
    let release = AndroidPlatformToolsInstaller::pinned_release_info()
        .map_err(|_| (1, "读取固定 Platform-Tools 来源清单失败。".to_owned()))?;
    println!(
        "固定版本：Google Android Platform-Tools {}",
        release.version
    );
    println!("官方来源：{}", release.official_url);
    println!("SHA-256：{}", release.sha256);
    println!(
        "安装目录：runtimes/android/platform-tools/{}",
        release.version
    );
    println!("许可证：{} ({})", release.license, release.license_url);
    println!("计划仅下载、校验并安装本机 ADB 工具；不会连接或修改手机。已存在版本不会覆盖。");
    if !options.contains_key("--confirm") {
        println!("未提供 --confirm；仅显示预览，未下载或安装文件。追加 --confirm 并输入精确确认短语后执行。");
        return Ok(());
    }
    if !confirm_platform_tools_install()? {
        return Ok(());
    }

    AndroidPlatformToolsInstaller::new(android_app_root())
        .install_pinned(&cancellation_token())
        .map_err(|_| {
            (
                1,
                "Platform-Tools 安装失败；请检查网络、权限和运行日志。".to_owned(),
            )
        })?;
    println!(
        "Platform-Tools {} 已安装并通过 adb version 验证。",
        release.version
    );
    Ok(())
}

fn confirm_platform_tools_install() -> Result<bool, (u8, String)> {
    let stdin = io::stdin();
    if !stdin.is_terminal() || !io::stdout().is_terminal() {
        return Err((
            2,
            "提供了 --confirm，但标准输入或输出不是交互终端；未下载或安装文件。".to_owned(),
        ));
    }
    println!("精确确认短语：{ANDROID_PLATFORM_TOOLS_INSTALL_CONFIRMATION}");
    print!("请完整输入该短语以执行本机安装：");
    let _ = io::stdout().flush();
    let mut input = String::new();
    match stdin.read_line(&mut input) {
        Ok(_)
            if input.trim_end_matches(|character| character == '\r' || character == '\n')
                == ANDROID_PLATFORM_TOOLS_INSTALL_CONFIRMATION =>
        {
            Ok(true)
        }
        _ => Err((2, "确认短语不匹配或无法读取；未下载或安装文件。".to_owned())),
    }
}

fn run_recipe_coverage(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--recipe"])?;
    let catalog = AndroidRecipeCatalogProvider
        .load()
        .map_err(|error| (1, format!("读取本机 Android 配方目录失败：{error}")))?;
    let mut summary = AndroidRecipeCoverageSummary {
        recipe_count: catalog.recipes.len(),
        shared_migration_gate_count: catalog.migration_gates.len(),
        ..AndroidRecipeCoverageSummary::default()
    };

    if let Some(recipe_id) = options.get("--recipe") {
        let Some(recipe) = catalog
            .recipes
            .iter()
            .find(|recipe| recipe.id == *recipe_id)
        else {
            return Err((2, "本机固定 Android 配方目录中没有该配方 ID。".to_owned()));
        };
        let report = app_integration::AndroidRecipeRunner::preview_source_semantics(&catalog, &recipe.id)
            .map_err(|_| (1, "生成本机 Android 配方覆盖摘要失败。".to_owned()))?;
        summary.recipe_id = Some(report.recipe_id.clone());
        summary.recipe_count = 1;
        summary.shared_migration_gate_count = report.shared_migration_gates.len();
        summary.recipe_migration_gate_count = report.recipe_migration_gates.len();
        summary.include(&report);
        print_recipe_coverage_summary(&summary);
        return Ok(());
    }

    for recipe in &catalog.recipes {
        let report = app_integration::AndroidRecipeRunner::preview_source_semantics(&catalog, &recipe.id)
            .map_err(|_| (1, "生成本机 Android 配方覆盖摘要失败。".to_owned()))?;
        summary.include(&report);
    }

    print_recipe_coverage_summary(&summary);
    Ok(())
}

#[derive(Default)]
struct AndroidRecipeCoverageSummary {
    recipe_id: Option<String>,
    recipe_count: usize,
    total_steps: usize,
    mapped_metadata_count: usize,
    partial_source_evidence_count: usize,
    unsupported_source_evidence_count: usize,
    unsupported_step_count: usize,
    shared_migration_gate_count: usize,
    recipe_migration_gate_count: usize,
    executable_step_count: usize,
}

impl AndroidRecipeCoverageSummary {
    fn include(&mut self, report: &AndroidRecipeCoverageReport) {
        self.total_steps += report.steps.len();
        self.mapped_metadata_count += report.mapped_metadata_count;
        self.partial_source_evidence_count += report.partial_source_evidence_count;
        self.unsupported_source_evidence_count += report.unsupported_source_evidence_count;
        self.unsupported_step_count += report.unsupported_step_count;
        self.executable_step_count += report.executable_step_count;
        self.recipe_migration_gate_count += report.recipe_migration_gates.len();
    }
}

fn print_recipe_coverage_summary(summary: &AndroidRecipeCoverageSummary) {
    println!("Android 配方静态迁移覆盖（仅本机固定目录；不访问设备）");
    if let Some(recipe_id) = &summary.recipe_id {
        println!("配方 ID：{recipe_id}");
    }
    println!("配方数：{}", summary.recipe_count);
    println!("来源步骤：{}", summary.total_steps);
    println!("仅分类映射：{}", summary.mapped_metadata_count);
    println!("部分来源证据：{}", summary.partial_source_evidence_count);
    println!(
        "缺少来源证据：{}",
        summary.unsupported_source_evidence_count
    );
    println!("未支持执行步骤：{}", summary.unsupported_step_count);
    println!(
        "未解除共享执行门槛：{}",
        summary.shared_migration_gate_count
    );
    println!("未解除逐配方门槛：{}", summary.recipe_migration_gate_count);
    println!("可执行步骤：{}", summary.executable_step_count);
    println!("来源行、来源步骤文本及页面证据未输出；该摘要不授权执行配方。");
}

fn run_page_check(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial", "--package", "--component", "--title"])?;
    let serial = required_option(&options, "--serial")?;
    let package = required_option(&options, "--package")?;
    let component = required_option(&options, "--component")?;
    let title = required_option(&options, "--title")?;
    let expectation = AndroidPageIdentityExpectation::new(package, component, title)
        .map_err(|message| (2, message.to_owned()))?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    let observation = AndroidPageIdentityProvider
        .observe(&session, &expectation, &cancellation)
        .map_err(|error| map_device_error(error, serial, "Android 页面身份检查失败"))?;
    let outcome = match observation.outcome {
        AndroidPageIdentityOutcome::Matched => "页面身份匹配",
        AndroidPageIdentityOutcome::WindowOwnerChanged => "检查期间窗口归属发生变化",
        AndroidPageIdentityOutcome::WindowOwnerUnknown => "窗口归属无法确认",
        AndroidPageIdentityOutcome::WindowOwnerMismatch => "窗口归属与预期不匹配",
        AndroidPageIdentityOutcome::PageTitleNotFound => "没有找到唯一可见的预期标题",
        AndroidPageIdentityOutcome::PageTitleAmbiguous => "预期标题重复出现，无法唯一识别",
    };
    println!("Android 页面身份检查：{outcome}");
    println!("可见标题精确匹配数：{}", observation.exact_title_matches);
    println!("该检查只作诊断，不执行点击、导航或设置变更；不输出页面文本或窗口归属。");
    if observation.outcome != AndroidPageIdentityOutcome::Matched {
        return Err((1, "页面身份未能唯一确认；未执行任何操作。".to_owned()));
    }
    Ok(())
}

fn run_upstream_version_check(args: &[String]) -> Result<(), (u8, String)> {
    if !args.is_empty() {
        return Err((2, usage()));
    }
    let result = AndroidAppVersionChecker
        .check_latest(ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION)
        .map_err(|_| (1, "读取 AndroidAdCleaner 上游版本失败。".to_owned()))?;
    let status = match result.status {
        AndroidAppUpdateStatus::UpdateAvailable => "上游存在比迁移基线更新的版本",
        AndroidAppUpdateStatus::UpToDate => "迁移基线不低于上游最新版本",
    };
    if result
        .release_url
        .as_deref()
        .is_some_and(|url| url != ANDROID_APP_RELEASE_PAGE)
    {
        return Err((1, "上游版本检查返回的发布页不符合固定值。".to_owned()));
    }
    println!("检查对象：AndroidAdCleaner 上游（不代表 AntiDefender 更新）");
    println!("本地迁移基线：{}", result.current_version);
    println!("上游最新版本：{}", result.latest_version);
    println!("结果：{status}");
    println!("固定发布页：{ANDROID_APP_RELEASE_PAGE}");
    println!("隐私范围：请求仅含固定 HTTP 头；远端仍可见请求源 IP，未发送设备或电脑标识。");
    Ok(())
}

fn run_adapt(args: &[String]) -> Result<(), (u8, String)> {
    let Some(command) = args.first() else {
        println!("{}", adaptation_usage());
        return Ok(());
    };
    if command == "-h" || command == "--help" {
        println!("{}", adaptation_usage());
        return Ok(());
    }
    match command.to_ascii_lowercase().as_str() {
        "explore" => run_adaptation_explore(&args[1..]),
        "draft" => run_adaptation_draft(&args[1..]),
        "tsv-summary" => run_adaptation_tsv_summary(&args[1..]),
        // Upstream `adapt gen` emits executable Python. Keep the command shape while generating
        // only the same bounded, non-executable Rust draft as `adapt draft save`.
        "gen" => run_adaptation_draft_save(&args[1..]),
        // Upstream `adapt check` interacts with device UI. This safe counterpart only validates
        // an already stored draft locally and explicitly does not claim device compatibility.
        "check" => run_adaptation_draft_check(&args[1..]),
        _ => Err((2, usage())),
    }
}

fn adaptation_usage() -> &'static str {
    "新机型适配辅助：\n  antidefender-cli android adapt explore --serial <SERIAL> [--package <PACKAGE> ...] [--output <TSV>]\n  antidefender-cli android adapt gen --report <JSON> --selections <JSON>\n  antidefender-cli android adapt gen --report <JSON> --input <TSV> --bindings <JSON> [--pick <TXT> ...]\n  antidefender-cli android adapt tsv-summary --input <TSV> [--pick <TXT> ...]\n  antidefender-cli android adapt check --id <DRAFT_ID>\n\nexplore 只导航和读取，不接受协议、不授予权限、不拨动开关；TSV 仅写入本机新文件，默认文件名按设备型号生成。草稿不可执行。"
}

fn run_adaptation_explore(args: &[String]) -> Result<(), (u8, String)> {
    let (serial, packages, output_path) = parse_adaptation_explore_options(args)?;
    let cancellation = cancellation_token();
    let adb = adb_provider();
    let session = AndroidDeviceSession::new(adb, serial.clone(), cancellation.clone())
        .map_err(|error| map_device_error(error, &serial, "建立 Android 设备会话失败"))?;
    let device = session
        .read_device_info()
        .map_err(|error| map_device_error(error, &serial, "读取指定 Android 设备信息失败"))?;
    let report = AndroidAdaptationExplorer
        .explore(&session, &device, &packages, &cancellation)
        .map_err(|error| map_device_error(error, &serial, "Android 适配探路失败"))?;
    let output_path =
        output_path.unwrap_or_else(|| default_adaptation_exploration_path(&report.model));
    write_adaptation_exploration_report(&output_path, &report)?;
    let suspected_enabled = report
        .rows
        .iter()
        .filter(|row| row.suspected_ad && row.state == "开")
        .count();
    let run_status = if report.stopped_early {
        "因设备或页面状态未确认而提前停止"
    } else {
        "完成"
    };
    println!(
        "Android 适配探路{run_status}：处理 {} / {} 个应用，记录 {} 个开关，其中 {} 个疑似推广项处于开启状态。",
        report.attempted_packages,
        report.candidate_packages,
        report
            .rows
            .iter()
            .filter(|row| !row.page.is_empty())
            .count(),
        suspected_enabled
    );
    println!(
        "标签和页面路径仅写入本机 TSV；未输出到日志或上传。TSV 已使用新文件方式保存：{}",
        output_path.display()
    );
    Ok(())
}

fn parse_adaptation_explore_options(
    args: &[String],
) -> Result<(String, Vec<String>, Option<PathBuf>), (u8, String)> {
    let mut serial = None;
    let mut output = None;
    let mut packages = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let option = &args[index];
        if !["--serial", "--package", "--output"]
            .iter()
            .any(|allowed| option.eq_ignore_ascii_case(allowed))
        {
            return Err((
                2,
                format!("adapt explore 参数无效。\n{}", adaptation_usage()),
            ));
        }
        let value = args
            .get(index + 1)
            .filter(|value| !value.starts_with("--") && !value.trim().is_empty())
            .ok_or_else(|| (2, format!("参数 {option} 缺少值。")))?;
        if option.eq_ignore_ascii_case("--serial") {
            if serial.replace(value.clone()).is_some() {
                return Err((2, "参数 --serial 不能重复。".to_owned()));
            }
        } else if option.eq_ignore_ascii_case("--output") {
            if output.replace(PathBuf::from(value)).is_some() {
                return Err((2, "参数 --output 不能重复。".to_owned()));
            }
        } else {
            packages.push(value.clone());
            if packages.len() > 128 {
                return Err((2, "参数 --package 最多可重复 128 次。".to_owned()));
            }
        }
        index += 2;
    }
    let serial = serial.ok_or_else(|| (2, "缺少必需参数 --serial。".to_owned()))?;
    Ok((serial, packages, output))
}

fn default_adaptation_exploration_path(model: &str) -> PathBuf {
    let safe_model = model
        .chars()
        .take(64)
        .map(|character| {
            if character.is_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let safe_model = if safe_model.trim_matches('_').is_empty() {
        "未知型号".to_owned()
    } else {
        safe_model
    };
    PathBuf::from(format!("探路-{safe_model}.tsv"))
}

fn write_adaptation_exploration_report(
    path: &Path,
    report: &AndroidAdaptationExplorationReport,
) -> Result<(), (u8, String)> {
    let bytes = report.to_tsv().map_err(|_| {
        (
            1,
            "Android 探路 TSV 超过本机输出限制；没有写入文件。".to_owned(),
        )
    })?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| (1, "无法创建指定 TSV；若文件已存在，不会覆盖。".to_owned()))?;
    if file.write_all(&bytes).is_err() || file.sync_all().is_err() {
        let _ = file.set_len(0);
        let _ = file.sync_all();
        return Err((
            1,
            "Android 探路 TSV 写入失败；已尝试清空新建文件。".to_owned(),
        ));
    }
    Ok(())
}

fn run_adaptation_tsv_summary(args: &[String]) -> Result<(), (u8, String)> {
    let (input_path, pick_paths) = parse_adaptation_tsv_summary_options(args)?;
    let bytes =
        read_bounded_adaptation_input(&input_path, ANDROID_ADAPTATION_TSV_MAX_BYTES, "探路 TSV")?;
    let mut pick_titles = Vec::new();
    let mut total_pick_bytes = 0usize;
    for path in &pick_paths {
        let pick_bytes =
            read_bounded_adaptation_input(path, ANDROID_ADAPTATION_PICK_MAX_BYTES, "探路勾选清单")?;
        total_pick_bytes = total_pick_bytes.saturating_add(pick_bytes.len());
        if total_pick_bytes > MAX_ADAPTATION_PICK_TOTAL_BYTES {
            return Err((2, "探路勾选清单总大小超过 1 MiB 本机解析上限。".to_owned()));
        }
        let titles =
            parse_android_adaptation_pick_titles(&pick_bytes).map_err(|error| (2, error))?;
        append_adaptation_pick_titles(&mut pick_titles, titles)?;
    }
    let summary = summarize_android_adaptation_tsv_with_picks(&bytes, &pick_titles)
        .map_err(|error| (2, error))?;
    print_adaptation_tsv_summary(&summary);
    print_adaptation_tsv_digest(&android_adaptation_tsv_sha256(&bytes));
    Ok(())
}

fn parse_adaptation_tsv_summary_options(
    args: &[String],
) -> Result<(String, Vec<String>), (u8, String)> {
    let mut input_path = None;
    let mut pick_paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let option = &args[index];
        if !option.eq_ignore_ascii_case("--input") && !option.eq_ignore_ascii_case("--pick") {
            return Err((2, "adapt tsv-summary 包含不支持的参数。".to_owned()));
        }
        let Some(value) = args
            .get(index + 1)
            .filter(|value| !value.starts_with("--") && !value.trim().is_empty())
        else {
            return Err((2, "adapt tsv-summary 参数缺少文件路径。".to_owned()));
        };
        if option.eq_ignore_ascii_case("--input") {
            if input_path.replace(value.clone()).is_some() {
                return Err((2, "参数 --input 不能重复。".to_owned()));
            }
        } else if option.eq_ignore_ascii_case("--pick") {
            if pick_paths.len() == MAX_ADAPTATION_PICK_FILES {
                return Err((2, "最多可以指定 8 个 --pick 清单。".to_owned()));
            }
            pick_paths.push(value.clone());
        }
        index += 2;
    }
    input_path
        .map(|input_path| (input_path, pick_paths))
        .ok_or_else(|| (2, "缺少必需参数 --input。".to_owned()))
}

fn parse_adaptation_tsv_draft_options(
    args: &[String],
) -> Result<(String, String, String, Vec<String>), (u8, String)> {
    let mut report_path = None;
    let mut input_path = None;
    let mut bindings_path = None;
    let mut pick_paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let option = &args[index];
        if !["--report", "--input", "--bindings", "--pick"]
            .iter()
            .any(|allowed| option.eq_ignore_ascii_case(allowed))
        {
            return Err((2, "adapt gen TSV 模式包含不支持的参数。".to_owned()));
        }
        let Some(value) = args
            .get(index + 1)
            .filter(|value| !value.starts_with("--") && !value.trim().is_empty())
        else {
            return Err((2, "adapt gen TSV 模式参数缺少文件路径。".to_owned()));
        };
        if option.eq_ignore_ascii_case("--report") {
            if report_path.replace(value.clone()).is_some() {
                return Err((2, "参数 --report 不能重复。".to_owned()));
            }
        } else if option.eq_ignore_ascii_case("--input") {
            if input_path.replace(value.clone()).is_some() {
                return Err((2, "参数 --input 不能重复。".to_owned()));
            }
        } else if option.eq_ignore_ascii_case("--bindings") {
            if bindings_path.replace(value.clone()).is_some() {
                return Err((2, "参数 --bindings 不能重复。".to_owned()));
            }
        } else {
            if pick_paths.len() == MAX_ADAPTATION_PICK_FILES {
                return Err((2, "最多可以指定 8 个 --pick 清单。".to_owned()));
            }
            pick_paths.push(value.clone());
        }
        index += 2;
    }
    Ok((
        report_path.ok_or_else(|| (2, "缺少必需参数 --report。".to_owned()))?,
        input_path.ok_or_else(|| (2, "缺少必需参数 --input。".to_owned()))?,
        bindings_path.ok_or_else(|| (2, "缺少必需参数 --bindings。".to_owned()))?,
        pick_paths,
    ))
}

fn append_adaptation_pick_titles(
    all_titles: &mut Vec<String>,
    next_titles: Vec<String>,
) -> Result<(), (u8, String)> {
    all_titles
        .len()
        .checked_add(next_titles.len())
        .filter(|total| *total <= ANDROID_ADAPTATION_PICK_MAX_ROWS)
        .ok_or_else(|| {
            (
                2,
                "探路勾选标题总行数超过 20,000 条本机解析上限。".to_owned(),
            )
        })?;
    all_titles.extend(next_titles);
    Ok(())
}

fn read_bounded_adaptation_input(
    path: &str,
    max_bytes: usize,
    description: &str,
) -> Result<Vec<u8>, (u8, String)> {
    let metadata =
        std::fs::metadata(path).map_err(|_| (2, format!("无法读取指定的{description}文件。")))?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        return Err((2, format!("{description}文件无效或超过本机解析上限。")));
    }
    let file =
        std::fs::File::open(path).map_err(|_| (2, format!("无法读取指定的{description}文件。")))?;
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| (2, format!("读取{description}文件失败。")))?;
    if bytes.len() > max_bytes {
        return Err((2, format!("{description}文件超过本机解析上限。")));
    }
    Ok(bytes)
}

fn print_adaptation_tsv_summary(summary: &AndroidAdaptationTsvSummary) {
    println!("本机离线探路 TSV 摘要；未连接设备、未创建草稿或修改文件。");
    println!("数据行：{}", summary.data_rows);
    println!("候选开关：{}", summary.candidate_switches);
    println!("忽略占位行：{}", summary.ignored_placeholder_rows);
    println!("人工选择的支持动作：{}", summary.selected_action_switches);
    println!("人工选择的保护项：{}", summary.selected_protection_switches);
    println!(
        "人工选择的未支持项：{}",
        summary.selected_unsupported_switches
    );
    println!(
        "未选中的疑似广告项：{}",
        summary.unselected_suspected_ad_switches
    );
    println!(
        "当前开启的疑似广告项：{}",
        summary.currently_open_suspected_ad_switches
    );
    println!("重复选择行：{}", summary.duplicate_selected_switch_rows);
    println!("未匹配的人工标题：{}", summary.unmatched_pick_titles);
}

fn print_adaptation_tsv_digest(sha256: &str) {
    println!("TSV 内容 SHA-256（人工绑定使用）：{sha256}");
    println!("未输出或保存文件路径、包名、页面名或开关标题。");
}

fn run_adaptation_draft(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    match action.to_ascii_lowercase().as_str() {
        "save" => run_adaptation_draft_save(&args[1..]),
        "list" => {
            if args.len() != 1 {
                return Err((2, usage()));
            }
            let summaries = WindowsAndroidAdaptationDraftStore
                .list()
                .map_err(|_| (1, "读取机型草稿列表失败。".to_owned()))?;
            if summaries.is_empty() {
                println!("当前没有已保存的 Android 机型草稿。");
                return Ok(());
            }
            for summary in summaries {
                println!(
                    "{} · {} · {} · Android {} · {} 个步骤",
                    summary.draft_id,
                    summary.brand_family,
                    summary.model,
                    summary.android_release,
                    summary.step_count
                );
            }
            Ok(())
        }
        "show" => {
            let options = parse_options(&args[1..], &["--id"])?;
            let draft_id = required_option(&options, "--id")?;
            let envelope = WindowsAndroidAdaptationDraftStore
                .inspect(draft_id)
                .map_err(|_| (1, "无法读取该 Android 机型草稿。".to_owned()))?;
            if envelope.draft.executable {
                return Err((1, "草稿状态校验失败；拒绝显示可执行草稿。".to_owned()));
            }
            let json = serde_json::to_string_pretty(&envelope)
                .map_err(|_| (1, "Android 机型草稿无法编码。".to_owned()))?;
            println!("仅含探路摘要与人工填写内容；不含设备序列号或手机原始页面文本。\n{json}");
            Ok(())
        }
        "check" => run_adaptation_draft_check(&args[1..]),
        _ => Err((2, usage())),
    }
}

fn run_adaptation_draft_save(args: &[String]) -> Result<(), (u8, String)> {
    if args.iter().any(|argument| {
        ["--input", "--bindings", "--pick"]
            .iter()
            .any(|option| argument.eq_ignore_ascii_case(option))
    }) {
        return run_adaptation_draft_save_from_tsv(args);
    }
    let options = parse_options(args, &["--report", "--selections"])?;
    let report_path = required_option(&options, "--report")?;
    let selections_path = required_option(&options, "--selections")?;
    let report_bytes =
        read_bounded_json_input(report_path, MAX_DRAFT_REPORT_INPUT_BYTES, "探路报告")?;
    let selections_bytes =
        read_bounded_json_input(selections_path, MAX_DRAFT_SELECTION_INPUT_BYTES, "人工选择")?;
    let report: AndroidExplorationReport = serde_json::from_slice(&report_bytes)
        .map_err(|_| (2, "探路报告 JSON 格式无效或包含未知字段。".to_owned()))?;
    let selections: Vec<AndroidToggleSelection> = serde_json::from_slice(&selections_bytes)
        .map_err(|_| (2, "人工选择 JSON 格式无效或包含未知字段。".to_owned()))?;
    let draft = generate_android_recipe_draft(&report, &selections)
        .map_err(|_| (2, "无法根据该探路报告与人工选择生成安全草稿。".to_owned()))?;
    save_android_adaptation_draft(report, draft)
}

fn run_adaptation_draft_save_from_tsv(args: &[String]) -> Result<(), (u8, String)> {
    let (report_path, tsv_path, bindings_path, pick_paths) =
        parse_adaptation_tsv_draft_options(args)?;
    let report_bytes =
        read_bounded_json_input(&report_path, MAX_DRAFT_REPORT_INPUT_BYTES, "探路报告")?;
    let tsv_bytes =
        read_bounded_adaptation_input(&tsv_path, ANDROID_ADAPTATION_TSV_MAX_BYTES, "探路 TSV")?;
    let bindings_bytes = read_bounded_json_input(
        &bindings_path,
        MAX_DRAFT_SELECTION_INPUT_BYTES,
        "TSV 人工绑定",
    )?;
    let mut pick_titles = Vec::new();
    let mut total_pick_bytes = 0usize;
    for path in &pick_paths {
        let pick_bytes =
            read_bounded_adaptation_input(path, ANDROID_ADAPTATION_PICK_MAX_BYTES, "探路勾选清单")?;
        total_pick_bytes = total_pick_bytes.saturating_add(pick_bytes.len());
        if total_pick_bytes > MAX_ADAPTATION_PICK_TOTAL_BYTES {
            return Err((2, "探路勾选清单总大小超过 1 MiB 本机解析上限。".to_owned()));
        }
        let titles =
            parse_android_adaptation_pick_titles(&pick_bytes).map_err(|error| (2, error))?;
        append_adaptation_pick_titles(&mut pick_titles, titles)?;
    }

    let report: AndroidExplorationReport = serde_json::from_slice(&report_bytes)
        .map_err(|_| (2, "探路报告 JSON 格式无效或包含未知字段。".to_owned()))?;
    let bindings: AndroidAdaptationTsvDraftBindings = serde_json::from_slice(&bindings_bytes)
        .map_err(|_| (2, "TSV 人工绑定 JSON 格式无效或包含未知字段。".to_owned()))?;
    let draft =
        generate_android_recipe_draft_from_tsv(&report, &tsv_bytes, &pick_titles, &bindings)
            .map_err(|_| {
                (
                    2,
                    "TSV、探路报告与人工绑定未通过安全校验；未生成草稿。".to_owned(),
                )
            })?;
    let summary = summarize_android_adaptation_tsv_with_picks(&tsv_bytes, &pick_titles)
        .map_err(|_| (2, "无法读取探路 TSV 摘要。".to_owned()))?;
    println!(
        "TSV 摘要：保护项跳过 {} 条，重复选择行 {} 条。",
        summary.selected_protection_switches, summary.duplicate_selected_switch_rows,
    );
    save_android_adaptation_draft(report, draft)
}

fn save_android_adaptation_draft(
    report: AndroidExplorationReport,
    draft: app_core::android_adaptation::AndroidRecipeDraft,
) -> Result<(), (u8, String)> {
    let diagnostics = validate_android_recipe_draft(&report, &draft);
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == AndroidRecipeDiagnosticSeverity::Error)
    {
        return Err((2, "机型草稿自检失败；未保存草稿。".to_owned()));
    }
    for diagnostic in diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == AndroidRecipeDiagnosticSeverity::Warning)
    {
        println!("自检提示：{}", diagnostic.message);
    }
    if draft.executable {
        return Err((2, "草稿不得标记为可执行；未保存草稿。".to_owned()));
    }
    let summary = WindowsAndroidAdaptationDraftStore
        .create(report, draft)
        .map_err(|_| (1, "机型草稿保存失败；未覆盖任何现有草稿。".to_owned()))?;
    println!(
        "Rust 不可执行草稿已保存：{} · {} · {} · {} 个步骤",
        summary.draft_id, summary.brand_family, summary.model, summary.step_count
    );
    Ok(())
}

fn run_adaptation_draft_check(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--id"])?;
    let draft_id = required_option(&options, "--id")?;
    let envelope = WindowsAndroidAdaptationDraftStore
        .inspect(draft_id)
        .map_err(|_| (1, "无法读取或校验该 Android 机型草稿。".to_owned()))?;
    if envelope.draft.executable {
        return Err((1, "草稿状态校验失败；拒绝接受可执行草稿。".to_owned()));
    }
    let diagnostics = validate_android_recipe_draft(&envelope.report, &envelope.draft);
    for diagnostic in &diagnostics {
        match diagnostic.severity {
            AndroidRecipeDiagnosticSeverity::Warning => {
                println!("自检提示 [{}]：{}", diagnostic.code, diagnostic.message);
            }
            AndroidRecipeDiagnosticSeverity::Error => {
                eprintln!("自检错误 [{}]：{}", diagnostic.code, diagnostic.message);
            }
        }
    }
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == AndroidRecipeDiagnosticSeverity::Error)
    {
        return Err((1, "机型草稿离线自检失败；未访问手机。".to_owned()));
    }
    println!(
        "机型草稿离线自检通过：{} · {} · {} 个步骤；未连接设备、未运行配方，草稿仍不可执行。",
        envelope.draft.draft_id,
        envelope.report.model,
        envelope.draft.steps.len()
    );
    Ok(())
}

fn read_bounded_json_input(
    path: &str,
    max_bytes: usize,
    description: &str,
) -> Result<Vec<u8>, (u8, String)> {
    let metadata = std::fs::metadata(path)
        .map_err(|_| (2, format!("无法读取指定的{description} JSON 文件。")))?;
    if !metadata.is_file() || metadata.len() > max_bytes as u64 {
        return Err((2, format!("{description} JSON 文件无效或超过大小限制。")));
    }
    let file = std::fs::File::open(path)
        .map_err(|_| (2, format!("无法读取指定的{description} JSON 文件。")))?;
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| (2, format!("读取{description} JSON 文件失败。")))?;
    if bytes.len() > max_bytes {
        return Err((2, format!("{description} JSON 文件超过大小限制。")));
    }
    Ok(bytes)
}

fn run_devices(args: &[String]) -> Result<(), (u8, String)> {
    if !args.is_empty() {
        // A serial must be selected explicitly before reading device properties.
        return run_check(args);
    }
    let adb = adb_provider();
    let devices = adb
        .list_devices(&cancellation_token())
        .map_err(|error| (1, format!("读取 Android 设备列表失败：{error}")))?;
    if devices.is_empty() {
        println!(
            "没有发现 Android 设备。检查数据线、USB 调试授权或无线调试连接；准备步骤见 runtimes/android-cleanad/docs/01-准备工作.md。"
        );
        return Ok(());
    }
    for (index, device) in devices.iter().enumerate() {
        let guidance = device_connection_guidance(device.connection_state);
        let guidance = guidance
            .map(|value| format!("（{value}）"))
            .unwrap_or_default();
        println!(
            "设备 {}：{} · {}{}",
            index + 1,
            device.redacted_label(),
            device.connection_state.label(),
            guidance
        );
    }
    println!("设备序列号已省略；操作命令必须由用户显式提供 --serial。");
    println!("查看单台已授权设备的只读属性与配方匹配：android devices --serial <SERIAL>。");
    Ok(())
}

fn device_connection_guidance(state: AndroidConnectionState) -> Option<&'static str> {
    match state {
        AndroidConnectionState::Unauthorized => Some("请在手机上点“允许 USB 调试”"),
        AndroidConnectionState::Offline => Some("请重插数据线或重开无线调试"),
        AndroidConnectionState::Device
        | AndroidConnectionState::Missing
        | AndroidConnectionState::Unknown => None,
    }
}

fn run_components(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let session = device_session(serial)?;
    let components = AndroidCleanupScanner
        .scan_components(&session, &cancellation_token())
        .map_err(|error| map_device_error(error, serial, "读取 Android 组件状态失败"))?;
    if components.is_empty() {
        println!("当前设备未发现固定策略清单中的已安装组件。");
        return Ok(());
    }
    for component in &components {
        println!(
            "{} · {} · {} · {}",
            component.display_name,
            component.kind.label(),
            component.state.label(),
            component_eligibility_label(component)
        );
    }
    println!("仅输出固定策略清单名称；未输出设备序列号。");
    Ok(())
}

fn run_channels_command(args: &[String]) -> Result<(), (u8, String)> {
    if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("export"))
    {
        run_channel_export(&args[1..])
    } else if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("preview"))
    {
        run_channel_preview(&args[1..])
    } else if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("verify"))
    {
        run_channel_verify(&args[1..])
    } else if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("disable"))
    {
        run_channel_disable(&args[1..])
    } else if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("enable"))
    {
        run_channel_enable(&args[1..])
    } else if args
        .first()
        .is_some_and(|action| action.eq_ignore_ascii_case("restore"))
    {
        run_channel_restore(&args[1..])
    } else {
        run_channels(args)
    }
}

fn run_channels(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let session = device_session(serial)?;
    let scan = AndroidNotificationChannelScanner
        .scan(&session, &cancellation_token())
        .map_err(|error| map_device_error(error, serial, "读取通知渠道候选失败"))?;
    println!(
        "通知渠道候选：{} 项（只读，未勾选、未写入）。",
        scan.candidates.len()
    );
    println!(
        "跳过渠道：{} 项。渠道名称、标识和通知正文均未输出。",
        scan.skipped.disabled
            + scan.skipped.deleted
            + scan.skipped.app_notifications_blocked
            + scan.skipped.not_marketing
            + scan.skipped.service_or_system
            + scan.skipped.protected
            + scan.skipped.system_locked
            + scan.skipped.foreground_service
            + scan.skipped.truncated_id
            + scan.skipped.unknown
    );
    Ok(())
}

fn run_channel_export(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial", "--output", "--format"])?;
    let format = match options
        .get("--format")
        .map(String::as_str)
        .unwrap_or("json")
    {
        value if value.eq_ignore_ascii_case("json") => NotificationChannelExportFormat::Json,
        value if value.eq_ignore_ascii_case("tsv") => NotificationChannelExportFormat::Tsv,
        _ => return Err((2, "通知渠道导出格式必须是 json 或 tsv。".to_owned())),
    };
    let serial = required_option(&options, "--serial")?;
    let output_path = validate_android_export_path(required_option(&options, "--output")?)?;
    let session = device_session(serial)?;
    let scan = AndroidNotificationChannelScanner
        .scan(&session, &cancellation_token())
        .map_err(|error| map_device_error(error, serial, "读取通知渠道候选失败"))?;
    let (exported_count, unsupported_count) =
        write_channel_candidates(&output_path, &scan, format)?;
    println!(
        "已导出 {} 项通知渠道候选（{}）到指定的新文件；没有写入设备。",
        exported_count,
        match format {
            NotificationChannelExportFormat::Json => "JSON",
            NotificationChannelExportFormat::Tsv => "TSV",
        }
    );
    println!("导出不含设备序列号、通知正文或原始系统响应。文件已使用 create_new 创建，不会覆盖已有文件。");
    if format == NotificationChannelExportFormat::Tsv {
        println!("TSV 含包名、渠道 ID、渠道名三列；不含应用名。每批 verify/启用/关闭最多接受 512 个目标，超出时请编辑或拆分清单。");
        if unsupported_count > 0 {
            println!("另有 {unsupported_count} 项的渠道 ID 超出当前 Rust 写入入口支持范围，未放入 TSV；如需查看完整候选，请使用默认 JSON 格式。");
        }
    }
    Ok(())
}

fn write_channel_candidates(
    path: &Path,
    scan: &app_core::android_notification_channels::AndroidNotificationChannelScan,
    format: NotificationChannelExportFormat,
) -> Result<(usize, usize), (u8, String)> {
    let (bytes, exported_count, unsupported_count) = match format {
        NotificationChannelExportFormat::Json => {
            let document = serde_json::json!({
                "schemaVersion": 1,
                "candidateCount": scan.candidates.len(),
                "candidates": scan.candidates.iter().map(|candidate| {
                    serde_json::json!({
                        "packageName": candidate.package_name.as_str(),
                        "channelId": candidate.channel_id.as_str(),
                        "channelName": candidate.name.as_str(),
                    })
                }).collect::<Vec<_>>(),
            });
            let bytes = serde_json::to_vec_pretty(&document)
                .map_err(|_| (1, "通知渠道候选无法编码为 JSON；没有写入文件。".to_owned()))?;
            (bytes, scan.candidates.len(), 0)
        }
        NotificationChannelExportFormat::Tsv => {
            let (bytes, unsupported_count) = encode_channel_candidates_tsv(&scan.candidates)?;
            (
                bytes,
                scan.candidates.len().saturating_sub(unsupported_count),
                unsupported_count,
            )
        }
    };
    let max_bytes = match format {
        NotificationChannelExportFormat::Json => MAX_NOTIFICATION_CHANNEL_EXPORT_BYTES,
        NotificationChannelExportFormat::Tsv => MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES,
    };
    if bytes.len() > max_bytes {
        return Err((
            1,
            match format {
                NotificationChannelExportFormat::Json => {
                    "通知渠道 JSON 导出超过 4 MiB 限制；没有写入文件。".to_owned()
                }
                NotificationChannelExportFormat::Tsv => {
                    "通知渠道 TSV 导出超过 1 MiB 限制；没有写入文件。".to_owned()
                }
            },
        ));
    }
    // The device scan can take time, so recheck every parent immediately before opening the file.
    let path = validate_android_export_path(&path.to_string_lossy())?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| {
            (
                1,
                "无法创建指定的新文件；若文件已存在或父目录不符合要求，不会覆盖。".to_owned(),
            )
        })?;
    if file.write_all(&bytes).is_err() {
        let _ = file.set_len(0);
        let _ = file.sync_all();
        return Err((1, "写入通知渠道候选失败；已尝试清空新建文件。".to_owned()));
    }
    if file.sync_all().is_err() {
        let _ = file.set_len(0);
        let _ = file.sync_all();
        return Err((
            1,
            "通知渠道候选未能可靠写入；已尝试清空新建文件。".to_owned(),
        ));
    }
    Ok((exported_count, unsupported_count))
}

fn encode_channel_candidates_tsv(
    candidates: &[app_core::android_notification_channels::AndroidNotificationChannelCandidate],
) -> Result<(Vec<u8>, usize), (u8, String)> {
    let mut bytes = Vec::new();
    let mut unsupported_count = 0usize;
    for candidate in candidates {
        if !is_actionable_notification_channel_id_for_export(&candidate.channel_id) {
            unsupported_count += 1;
            continue;
        }
        if !is_valid_android_channel_package_name(&candidate.package_name)
            || candidate.channel_id.is_empty()
            || candidate.channel_id.len() > 512
            || candidate.channel_id.chars().any(char::is_control)
            || candidate.name.len() > 1024
            || candidate.name.chars().any(char::is_control)
        {
            return Err((
                1,
                "通知渠道候选包含 TSV 无法安全表示的字段；没有写入文件。请改用默认 JSON 格式。"
                    .to_owned(),
            ));
        }
        let row_len = candidate
            .package_name
            .len()
            .checked_add(candidate.channel_id.len())
            .and_then(|length| length.checked_add(candidate.name.len()))
            .and_then(|length| length.checked_add(3))
            .ok_or_else(|| (1, "通知渠道 TSV 大小计算溢出；没有写入文件。".to_owned()))?;
        if bytes
            .len()
            .checked_add(row_len)
            .is_none_or(|length| length > MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES)
        {
            return Err((
                1,
                "通知渠道 TSV 导出超过 1 MiB 限制；没有写入文件。".to_owned(),
            ));
        }
        bytes
            .try_reserve(row_len)
            .map_err(|_| (1, "为通知渠道 TSV 分配内存失败；没有写入文件。".to_owned()))?;
        bytes.extend_from_slice(candidate.package_name.as_bytes());
        bytes.push(b'\t');
        bytes.extend_from_slice(candidate.channel_id.as_bytes());
        bytes.push(b'\t');
        bytes.extend_from_slice(candidate.name.as_bytes());
        bytes.push(b'\n');
    }
    Ok((bytes, unsupported_count))
}

fn is_actionable_notification_channel_id_for_export(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':'))
}

fn validate_android_export_path(value: &str) -> Result<PathBuf, (u8, String)> {
    let path = PathBuf::from(value);
    let file_name = path.file_name();
    if !path.is_absolute()
        || file_name.is_none()
        || file_name.is_some_and(|name| name.to_string_lossy().contains(':'))
        || path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err((2, "--output 必须是无相对跳转的绝对文件路径。".to_owned()));
    }
    let parent = path
        .parent()
        .ok_or_else(|| (2, "--output 必须指向已有普通目录中的新文件。".to_owned()))?;
    for directory in parent.ancestors() {
        let metadata = std::fs::symlink_metadata(directory)
            .map_err(|_| (2, "--output 的父目录必须已存在且为普通目录。".to_owned()))?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err((
                2,
                "--output 的所有父目录必须是普通目录，不能是符号链接或重解析点。".to_owned(),
            ));
        }
    }
    Ok(path)
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return metadata.file_attributes() & 0x400 != 0;
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn run_channel_preview(args: &[String]) -> Result<(), (u8, String)> {
    let (serial, selected) = parse_channel_preview_options(args)?;
    let cancellation = cancellation_token();
    let session = device_session_with_token(&serial, cancellation.clone())?;
    let scanner = AndroidNotificationChannelScanner;
    let plan = scanner
        .plan_disable(&session, &selected, &cancellation)
        .map_err(|error| map_device_error(error, &serial, "生成通知渠道只读预览失败"))?;

    println!("通知渠道变更预览（preview-only）：没有写入设备，CLI 不提供应用此计划的操作。");
    for change in plan.changes() {
        println!(
            "包 {} · 渠道 {}（{}）：{} → {}",
            change.package_name,
            change.channel_id,
            change.name,
            if change.expected_enabled {
                "启用"
            } else {
                "关闭"
            },
            if change.desired_enabled {
                "启用"
            } else {
                "关闭"
            }
        );
    }
    println!(
        "共 {} 项；以上仅为当前设备的只读预览。",
        plan.changes().len()
    );
    Ok(())
}

fn run_channel_verify(args: &[String]) -> Result<(), (u8, String)> {
    let (serial, requested) = parse_channel_verify_options(args)?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(&serial, cancellation.clone())?;
    let verification = AndroidNotificationChannelScanner
        .verify_selected(&session, &requested, &cancellation)
        .map_err(|error| map_device_error(error, &serial, "复核通知渠道状态失败"))?;

    let labels = requested
        .iter()
        .map(|request| {
            (
                (
                    request.package_name.clone(),
                    request.channel_id.trim().to_owned(),
                ),
                request.label.as_str(),
            )
        })
        .collect::<HashMap<_, _>>();
    println!("通知渠道状态复核（只读；未修改设备）");
    for item in &verification.items {
        let state = match item.state {
            AndroidNotificationChannelObservedState::Enabled => "开启",
            AndroidNotificationChannelObservedState::Disabled => "关闭",
            AndroidNotificationChannelObservedState::Deleted => "已删除",
            AndroidNotificationChannelObservedState::AppNotificationsBlocked => {
                "应用通知总开关已关闭"
            }
            AndroidNotificationChannelObservedState::NotFound => "当前列表未找到",
            AndroidNotificationChannelObservedState::Unknown => "未知",
        };
        let protection = if item.protected {
            "受保护，不参与营销关闭"
        } else {
            "未命中保护规则"
        };
        let key = (item.package_name.clone(), item.channel_id.trim().to_owned());
        let label = labels
            .get(&key)
            .copied()
            .filter(|label| !label.is_empty())
            .unwrap_or(&item.channel_id);
        println!(
            "{} · {}：{}（{}）",
            item.package_name, label, state, protection
        );
    }
    println!(
        "所选项统计：仍开启且未命中保护规则 {} 项；状态未知 {} 项。",
        verification.still_enabled_unprotected, verification.unknown_count
    );
    println!(
        "只复核命令行或 TSV 清单显式指定的目标；未输出通知正文、原始系统输出或其他渠道，也未授权任何变更。设备序列号未输出。"
    );
    Ok(())
}

fn run_channel_disable(args: &[String]) -> Result<(), (u8, String)> {
    let mut apply_requested = false;
    let mut option_args = Vec::with_capacity(args.len());
    for argument in args {
        if argument.eq_ignore_ascii_case("--apply") {
            if apply_requested {
                return Err((2, "参数 --apply 不能重复。".to_owned()));
            }
            apply_requested = true;
        } else {
            option_args.push(argument.clone());
        }
    }

    // The shared selection parser validates either explicit package/channel IDs or a bounded
    // UTF-8 TSV before any device session is opened. TSV labels remain display-only metadata.
    let (serial, requested) = parse_channel_verify_options(&option_args)?;
    let selected = requested
        .into_iter()
        .map(|request| (request.package_name, request.channel_id))
        .collect::<Vec<_>>();
    let cancellation = cancellation_token();
    let session = device_session_with_token(&serial, cancellation.clone())?;
    let scanner = AndroidNotificationChannelScanner;
    let plan = scanner
        .plan_disable(&session, &selected, &cancellation)
        .map_err(|error| map_device_error(error, &serial, "生成通知渠道关闭预览失败"))?;

    println!("Android 通知渠道关闭预览");
    println!("目标设备：已由显式 --serial 绑定（序列号隐藏）。");
    for change in plan.changes() {
        println!(
            "包 {} · 渠道 {}（{}）：{} → {}",
            change.package_name,
            change.channel_id,
            change.name,
            enabled_label(change.expected_enabled),
            enabled_label(change.desired_enabled)
        );
    }
    println!("批次最多 512 项；每项重新核验系统设置页、应用归属和唯一开关，任一项无法确认时停止后续操作。");
    println!(
        "确认后先创建覆盖全部目标的一份本机执行前备份，再逐项关闭并复读验证；检测到应用或其他渠道副作用时会尝试回滚并停止批次。"
    );
    if !apply_requested {
        println!(
            "当前仅为预览，手机未修改。确认执行时追加 --apply，并在交互终端输入精确确认短语。"
        );
        return Ok(());
    }

    let mut confirmation_options = HashMap::new();
    confirmation_options.insert("--confirm".to_owned(), String::new());
    if !confirm_after_preview(
        &confirmation_options,
        ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
    )? {
        return Ok(());
    }

    let backups = AndroidBackupProvider::new();
    let result = scanner
        .apply_disable(
            &session,
            &plan,
            ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
            &backups,
            &cancellation,
        )
        .map_err(|error| map_device_error(error, &serial, "关闭通知渠道失败"))?;
    println!(
        "已关闭并复读验证 {} 个通知渠道。执行前备份 ID：{}",
        result.applied_count,
        result.backup_ids.join("、")
    );
    println!("设备序列号未输出；备份保留在本机 Android 备份目录。");
    if let Some(reason) = result.stopped_reason {
        return Err((
            1,
            format!("批次已部分完成并停止；未继续处理剩余渠道：{reason}"),
        ));
    }
    Ok(())
}

fn run_channel_restore(args: &[String]) -> Result<(), (u8, String)> {
    let mut apply_requested = false;
    let mut option_args = Vec::with_capacity(args.len());
    for argument in args {
        if argument.eq_ignore_ascii_case("--apply") {
            if apply_requested {
                return Err((2, "参数 --apply 不能重复。".to_owned()));
            }
            apply_requested = true;
        } else {
            option_args.push(argument.clone());
        }
    }

    let options = parse_options(&option_args, &["--serial", "--backup"])?;
    let serial = required_option(&options, "--serial")?;
    let backup_id = required_option(&options, "--backup")?;

    let cancellation = cancellation_token();
    let session = device_session_with_token(serial, cancellation.clone())?;
    let scanner = AndroidNotificationChannelScanner;
    let backups = AndroidBackupProvider::new();
    let plan = scanner
        .plan_restore(&session, backup_id, &backups, &cancellation)
        .map_err(|error| map_device_error(error, serial, "生成通知渠道恢复预览失败"))?;

    println!("Android 通知渠道恢复预览");
    println!("目标设备：已由显式 --serial 绑定（序列号隐藏）。");
    println!("来源备份：已在当前设备校验；预览列出其中需要恢复且当前仍受支持的渠道记录。");
    for change in plan.changes() {
        println!(
            "包 {} · 渠道 {}（{}）：{} → {}",
            change.package_name,
            change.channel_id,
            change.name,
            enabled_label(change.expected_enabled),
            enabled_label(change.desired_enabled)
        );
    }
    println!("确认后先创建覆盖全部目标的一份当前状态备份，再逐项按来源备份恢复启用状态并复读验证；任一项无法确认时停止后续操作，不恢复重要性等级。");
    if !apply_requested {
        println!(
            "当前仅为预览，手机未修改。确认执行时追加 --apply，并在交互终端输入精确确认短语。"
        );
        return Ok(());
    }

    let mut confirmation_options = HashMap::new();
    confirmation_options.insert("--confirm".to_owned(), String::new());
    if !confirm_after_preview(
        &confirmation_options,
        ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
    )? {
        return Ok(());
    }

    let result = scanner
        .apply_restore(
            &session,
            &plan,
            backup_id,
            ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
            &backups,
            &cancellation,
        )
        .map_err(|error| map_device_error(error, serial, "恢复通知渠道失败"))?;
    println!(
        "已恢复并复读验证 {} 个通知渠道。执行前备份 ID：{}",
        result.applied_count,
        result.backup_ids.join("、")
    );
    println!("设备序列号未输出；执行前备份保留在本机 Android 备份目录。手机仍停留在系统设置页。");
    if let Some(reason) = result.stopped_reason {
        return Err((
            1,
            format!("批次已部分完成并停止；未继续处理剩余渠道：{reason}"),
        ));
    }
    Ok(())
}

fn run_channel_enable(args: &[String]) -> Result<(), (u8, String)> {
    let mut apply_requested = false;
    let mut option_args = Vec::with_capacity(args.len());
    for argument in args {
        if argument.eq_ignore_ascii_case("--apply") {
            if apply_requested {
                return Err((2, "参数 --apply 不能重复。".to_owned()));
            }
            apply_requested = true;
        } else {
            option_args.push(argument.clone());
        }
    }

    let (serial, requested) = parse_channel_verify_options(&option_args)?;
    let cancellation = cancellation_token();
    let session = device_session_with_token(&serial, cancellation.clone())?;
    let scanner = AndroidNotificationChannelScanner;
    let plan = scanner
        .plan_enable(&session, &requested, &cancellation)
        .map_err(|error| map_device_error(error, &serial, "生成通知渠道启用预览失败"))?;

    println!("Android 通知渠道启用预览");
    println!("目标设备：已由显式 --serial 绑定（序列号隐藏）。");
    println!("只接受清单中明确指定、当前关闭且未命中保护/系统锁定规则的营销渠道。");
    let request_labels = requested
        .iter()
        .map(|request| {
            (
                (request.package_name.as_str(), request.channel_id.as_str()),
                request.label.as_str(),
            )
        })
        .collect::<HashMap<_, _>>();
    for change in plan.changes() {
        let key = (change.package_name.as_str(), change.channel_id.as_str());
        let label = request_labels
            .get(&key)
            .copied()
            .filter(|label| !label.trim().is_empty() && *label != change.channel_id.as_str());
        if let Some(label) = label {
            println!(
                "包 {} · 渠道 {:?}（清单说明 {:?}）：{} → {}",
                change.package_name,
                change.channel_id,
                label,
                enabled_label(change.expected_enabled),
                enabled_label(change.desired_enabled)
            );
        } else {
            println!(
                "包 {} · 渠道 {:?}：{} → {}",
                change.package_name,
                change.channel_id,
                enabled_label(change.expected_enabled),
                enabled_label(change.desired_enabled)
            );
        }
    }
    println!("确认后先创建覆盖全部目标的一份本机执行前备份，再逐项启用并复读系统/页面状态；任一项无法确认时停止后续操作。");
    if !apply_requested {
        println!(
            "当前仅为预览，手机未修改。确认执行时追加 --apply，并在交互终端输入精确确认短语。"
        );
        return Ok(());
    }

    let mut confirmation_options = HashMap::new();
    confirmation_options.insert("--confirm".to_owned(), String::new());
    if !confirm_after_preview(
        &confirmation_options,
        ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
    )? {
        return Ok(());
    }

    let backups = AndroidBackupProvider::new();
    let result = scanner
        .apply_enable(
            &session,
            &plan,
            ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
            &backups,
            &cancellation,
        )
        .map_err(|error| map_device_error(error, &serial, "启用通知渠道失败"))?;
    println!(
        "已启用并复读验证 {} 个通知渠道。执行前备份 ID：{}",
        result.applied_count,
        result.backup_ids.join("、")
    );
    println!("设备序列号未输出；执行前备份保留在本机 Android 备份目录，可用 channels restore 预览恢复关闭状态。");
    if let Some(reason) = result.stopped_reason {
        return Err((
            1,
            format!("批次已部分完成并停止；未继续处理剩余渠道：{reason}"),
        ));
    }
    Ok(())
}

fn run_status_json(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let cancellation = cancellation_token();
    let adb = adb_provider();
    let devices = adb
        .list_devices(&cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 设备列表失败"))?;
    let device = devices
        .into_iter()
        .find(|device| device.serial == serial)
        .ok_or_else(|| {
            (
                1,
                "未找到指定的已连接设备；请检查显式 --serial 与手机授权状态。".to_owned(),
            )
        })?;
    if device.connection_state != AndroidConnectionState::Device {
        return Err((1, "指定设备尚未连接并授权；状态 JSON 未生成。".to_owned()));
    }
    let session = AndroidDeviceSession::new(adb, serial.to_owned(), cancellation.clone())
        .map_err(|error| map_device_error(error, serial, "建立 Android 设备会话失败"))?;
    let snapshot = AndroidStatusSnapshotProvider
        .collect(&session, &device, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 状态摘要失败"))?;
    let json = snapshot
        .to_json()
        .map_err(|_| (1, "Android 状态摘要无法编码为受限 JSON。".to_owned()))?;
    println!("{json}");
    Ok(())
}

fn run_check(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let cancellation = cancellation_token();
    let (device, session) = selected_device_session(serial, cancellation.clone())?;
    let summary = AndroidDiagnosticsProvider
        .check(&session, &device, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 设备检查信息失败"))?;
    let input_injection_status = summary.input_injection_status;
    let blocked_package_summary = AndroidCleanupScanner
        .scan_blocked_package_summary(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 保护包状态失败"))?;
    let components = AndroidCleanupScanner
        .scan_components(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取固定广告组件与快应用状态失败"))?;
    let system_ads = component_policy_entries("system_ads")?;

    println!("Android 设备只读检查");
    println!("品牌：{}", summary.brand.as_deref().unwrap_or("无法确认"));
    println!("型号：{}", summary.model.as_deref().unwrap_or("无法确认"));
    println!(
        "Android 版本：{}",
        summary.android_release.as_deref().unwrap_or("无法确认")
    );
    println!(
        "设备构建版本：{}",
        summary.build.as_deref().unwrap_or("无法确认")
    );
    println!("锁屏状态：{}", lock_state_label(summary.lock_state));
    match summary.screen_size {
        Some(screen) => println!(
            "屏幕尺寸：{} × {}；折叠屏展开状态估算（非铰链检测）：{}",
            screen.width,
            screen.height,
            if screen.fold_open_likely() {
                "很可能已展开"
            } else {
                "未显示展开屏幕比例特征"
            }
        ),
        None => println!("屏幕尺寸与折叠屏展开状态：无法确认"),
    }
    match input_injection_status {
        AndroidInputInjectionStatus::NotApplicable => {
            println!("电脑点击权限：此品牌不使用 Xiaomi 专用探测。")
        }
        AndroidInputInjectionStatus::NoDenialObserved => println!(
            "电脑点击权限：未观察到 INJECT_EVENTS 拒绝；这不能证明实际触控一定可用。"
        ),
        AndroidInputInjectionStatus::Blocked => println!(
            "电脑点击权限：系统拒绝注入（INJECT_EVENTS）。请检查开发者选项中的 USB 调试（安全设置）。"
        ),
        AndroidInputInjectionStatus::Unknown => {
            println!("电脑点击权限：无法确认；未采纳不完整的设备输出。")
        }
    }
    match summary.stay_on_while_plugged_in {
        Some(value) => println!("插电常亮值：{value}"),
        None => println!("插电常亮值：无法确认"),
    }
    let developer_options = match summary.developer_options_enabled {
        Some(true) => "开启",
        Some(false) => "关闭",
        None => "无法确认",
    };
    println!("开发者选项：{developer_options}");
    let backup_availability = AndroidBackupProvider::new()
        .latest_for_device_model_status(&session, summary.model.as_deref(), &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取本机备份状态失败"))?;
    let backup_label = match backup_availability {
        AndroidBackupAvailability::AvailableForDevice => "存在同设备备份",
        AndroidBackupAvailability::NoIndexedBackups => "当前备份索引中未找到有效记录",
        AndroidBackupAvailability::Unknown => "无法确认设备绑定或本机索引状态",
    };
    println!("本机备份：{backup_label}");
    println!(
        "固定安全保护包（{} 项）：已挂起 {}、未挂起 {}、用户 0 未安装 {}、状态未知 {}。",
        blocked_package_summary.package_count,
        blocked_package_summary.suspended_count,
        blocked_package_summary.not_suspended_count,
        blocked_package_summary.not_installed_for_user_0_count,
        blocked_package_summary.unknown_count
    );
    println!("固定广告组件状态：");
    match summary.brand.as_deref().and_then(normalize_brand_family) {
        Some(brand_family) => {
            let applicable = system_ads
                .iter()
                .filter(|(_, _, family)| family.as_str() == brand_family)
                .collect::<Vec<_>>();
            let has_applicable = !applicable.is_empty();
            if !has_applicable {
                println!("  当前品牌没有上游固定广告包清单。");
            }
            let mut listed = 0usize;
            for (package_name, display_name, _) in applicable {
                let component = components.iter().find(|component| {
                    component.kind == AndroidCleanupComponentKind::SystemAds
                        && component.package_name.eq_ignore_ascii_case(package_name)
                });
                if component.is_none()
                    && brand_family == "xiaomi"
                    && is_xiaomi_msa_alias(package_name)
                {
                    // The upstream hides the absent domestic/global MSA counterpart.
                    continue;
                }
                listed += 1;
                match component {
                    Some(component) => println!(
                        "  {display_name} · 安装：已安装 · 挂起：{}",
                        system_ad_suspension_label(component.state)
                    ),
                    None => {
                        println!("  {display_name} · 安装：未安装（已验证包清单） · 挂起：不适用")
                    }
                }
            }
            if listed == 0 && has_applicable {
                println!("  未发现当前品牌固定清单中的已安装广告组件。");
            }
        }
        None => println!("  品牌无法确认；未推断适用的广告组件。"),
    }
    println!("固定快应用状态：");
    let mut quick_app_count = 0usize;
    for component in components
        .iter()
        .filter(|component| component.kind == AndroidCleanupComponentKind::QuickApp)
    {
        quick_app_count += 1;
        println!(
            "  {} · {} · 挂起：{} · 运行：{}",
            component.display_name,
            component.brand_family,
            quick_app_suspension_label(component.state),
            quick_app_running_label(component.running)
        );
    }
    if quick_app_count == 0 {
        println!("  已验证包清单中未发现固定清单的已安装快应用组件。");
    }
    if summary.recipe_catalog_available {
        println!("配方型号匹配：{}", recipe_match_label(summary.recipe_match));
        println!("配方构建匹配：{}", build_match_label(summary.build_match));
        println!(
            "配方实现：{} · 来源步骤 {} · 已映射动作 {} · 安全模式 {}",
            summary
                .implementation
                .map(recipe_implementation_label)
                .unwrap_or("无匹配配方"),
            summary.source_step_count,
            summary.mapped_action_count,
            if summary.safe_mode {
                "开启"
            } else {
                "关闭"
            }
        );
    } else {
        println!("机型配方：目录不可用，无法确认配方及构建匹配。");
    }
    let mut unconfirmed = summary
        .unconfirmed_fields
        .iter()
        .copied()
        .filter(|field| *field != AndroidStatusUnconfirmedField::InputBlocked)
        .map(unconfirmed_field_label)
        .collect::<Vec<_>>();
    if input_injection_status == AndroidInputInjectionStatus::Unknown {
        unconfirmed.push(unconfirmed_field_label(
            AndroidStatusUnconfirmedField::InputBlocked,
        ));
    }
    let unconfirmed = if unconfirmed.is_empty() {
        "无".to_owned()
    } else {
        unconfirmed.join("、")
    };
    println!("无法确认：{unconfirmed}。");
    println!(
        "检查仅读取设备状态、固定组件状态、保护包摘要、本机配方与备份绑定摘要；仅在 Xiaomi/Redmi/POCO 上发送不触发操作的 KEYCODE_UNKNOWN 以探测输入权限，未修改设备设置。设备序列号、原始包名、备份路径、完整应用清单和设备命令输出均未输出。"
    );
    Ok(())
}

fn run_ui_check(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    let summary = AndroidDiagnosticsProvider
        .ui_check(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取或解析当前 Android 页面失败"))?;

    println!("当前 Android 页面层级解析成功。");
    println!("屏幕：{} × {}", summary.screen_width, summary.screen_height);
    println!(
        "节点：{} · 可见：{} · 启用：{} · 可见开关类控件：{}",
        summary.node_count,
        summary.visible_node_count,
        summary.enabled_node_count,
        summary.toggle_like_node_count
    );
    println!(
        "只读检查：未点击、未修改设置；CLI 未输出或本地保存页面文字、资源 ID 和原始层级。设备端读取器使用临时文件并尝试删除。设备序列号未输出。"
    );
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AndroidUiListOptions {
    serial: String,
    show_content: bool,
    include_system_ui: bool,
}

fn parse_ui_list_options(args: &[String]) -> Result<AndroidUiListOptions, String> {
    let mut serial = None;
    let mut show_content = false;
    let mut include_system_ui = false;
    let mut index = 0;
    while index < args.len() {
        if args[index].eq_ignore_ascii_case("--serial") {
            if serial.is_some() {
                return Err("参数 --serial 不能重复。".to_owned());
            }
            serial = Some(
                args.get(index + 1)
                    .filter(|value| !value.starts_with("--") && !value.trim().is_empty())
                    .map(String::as_str)
                    .ok_or_else(|| "参数 --serial 缺少设备值。".to_owned())?,
            );
            index += 2;
        } else if args[index].eq_ignore_ascii_case("--show-content") {
            if show_content {
                return Err("参数 --show-content 不能重复。".to_owned());
            }
            show_content = true;
            index += 1;
        } else if args[index].eq_ignore_ascii_case("--include-systemui") {
            if include_system_ui {
                return Err("参数 --include-systemui 不能重复。".to_owned());
            }
            include_system_ui = true;
            index += 1;
        } else {
            return Err("ui-list 包含不支持的参数。".to_owned());
        }
    }
    let serial = serial.ok_or_else(|| "ui-list 需要 --serial <SERIAL>。".to_owned())?;
    if include_system_ui && !show_content {
        return Err("--include-systemui 仅能与 --show-content 同时使用。".to_owned());
    }
    Ok(AndroidUiListOptions {
        serial: serial.to_owned(),
        show_content,
        include_system_ui,
    })
}

fn run_ui_list(args: &[String]) -> Result<(), (u8, String)> {
    let options =
        parse_ui_list_options(args).map_err(|error| (2, format!("{error}\n{}", usage())))?;
    let serial = options.serial.as_str();

    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    if !options.show_content {
        let summary = AndroidDiagnosticsProvider
            .ui_check(&session, &cancellation)
            .map_err(|error| map_device_error(error, serial, "读取或解析当前 Android 页面失败"))?;
        println!("页面内容默认隐藏；如需在终端临时查看，请显式加 --show-content。\n");
        println!("屏幕：{} × {}", summary.screen_width, summary.screen_height);
        println!(
            "节点：{} · 可见：{} · 启用：{} · 可见开关类控件：{}",
            summary.node_count,
            summary.visible_node_count,
            summary.enabled_node_count,
            summary.toggle_like_node_count
        );
        println!("只读检查未点击或修改设置；设备序列号和原始层级未输出。\n");
        return Ok(());
    }

    let summary = AndroidDiagnosticsProvider
        .ui_content(&session, &cancellation, options.include_system_ui)
        .map_err(|error| map_device_error(error, serial, "读取或解析当前 Android 页面失败"))?;
    println!("当前 Android 页面（只读；文字仅输出到本次终端，不保存到日志、报告或备份）");
    println!("屏幕：{} × {}", summary.screen_width, summary.screen_height);
    println!("可见文字：");
    for entry in &summary.visible_text {
        println!("  {}", entry.text);
    }
    if summary.visible_text.is_empty() {
        println!("  （没有可访问文字）");
    }
    println!("标准开关：");
    for toggle in &summary.toggles {
        let state = match toggle.checked {
            Some(true) => "开启",
            Some(false) => "关闭",
            None => "未知",
        };
        let label = toggle.label.as_deref().unwrap_or("（无唯一可访问标签）");
        println!(
            "  [{} · {}] {}",
            state,
            if toggle.enabled { "可用" } else { "禁用" },
            label
        );
    }
    if summary.toggles.is_empty() {
        println!("  （没有可验证的标准开关；自绘控件不猜状态）");
    }
    if summary.hidden_system_ui_text_count > 0 {
        println!(
            "已隐藏 {} 条 Android System UI 文字；如确需查看通知/状态栏内容，可追加 --include-systemui。",
            summary.hidden_system_ui_text_count
        );
    }
    if summary.hidden_unknown_package_text_count > 0 {
        println!(
            "已隐藏 {} 条来源未知的页面文字；如确需查看，可显式追加 --include-systemui。",
            summary.hidden_unknown_package_text_count
        );
    }
    if summary.omitted_text_count > 0 || summary.omitted_toggle_count > 0 {
        println!(
            "达到输出上限，另省略 {} 条文字和 {} 个开关。",
            summary.omitted_text_count, summary.omitted_toggle_count
        );
    }
    println!(
        "开关标签或 checked 状态不明确时显示为未知；没有坐标、点击、翻页或写入动作。设备序列号未输出。"
    );
    if options.include_system_ui {
        println!(
            "已显式包含 System UI 和来源未知的文字；其中可能包含通知或个人信息。分享前请检查终端内容。"
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AndroidUiScanOptions {
    serial: String,
    show_content: bool,
    max_pages: usize,
}

fn parse_ui_scan_options(args: &[String]) -> Result<AndroidUiScanOptions, String> {
    let mut serial = None;
    let mut show_content = false;
    let mut max_pages = None;
    let mut index = 0;
    while index < args.len() {
        if args[index].eq_ignore_ascii_case("--serial") {
            if serial.is_some() {
                return Err("参数 --serial 不能重复。".to_owned());
            }
            serial = Some(
                args.get(index + 1)
                    .filter(|value| !value.starts_with("--") && !value.trim().is_empty())
                    .map(String::as_str)
                    .ok_or_else(|| "参数 --serial 缺少设备值。".to_owned())?,
            );
            index += 2;
        } else if args[index].eq_ignore_ascii_case("--show-content") {
            if show_content {
                return Err("参数 --show-content 不能重复。".to_owned());
            }
            show_content = true;
            index += 1;
        } else if args[index].eq_ignore_ascii_case("--max-pages") {
            if max_pages.is_some() {
                return Err("参数 --max-pages 不能重复。".to_owned());
            }
            let value = args
                .get(index + 1)
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| "参数 --max-pages 缺少页数。".to_owned())?;
            let parsed = value
                .parse::<usize>()
                .map_err(|_| "参数 --max-pages 必须是 1 到 60 之间的整数。".to_owned())?;
            if parsed == 0 || parsed > MAX_ANDROID_UI_SCAN_PAGES {
                return Err("参数 --max-pages 必须是 1 到 60 之间的整数。".to_owned());
            }
            max_pages = Some(parsed);
            index += 2;
        } else {
            return Err("ui-scan 包含不支持的参数。".to_owned());
        }
    }
    let serial = serial.ok_or_else(|| "ui-scan 需要 --serial <SERIAL>。".to_owned())?;
    Ok(AndroidUiScanOptions {
        serial: serial.to_owned(),
        show_content,
        max_pages: max_pages.unwrap_or(MAX_ANDROID_UI_SCAN_PAGES),
    })
}

fn run_ui_scan(args: &[String]) -> Result<(), (u8, String)> {
    let options =
        parse_ui_scan_options(args).map_err(|error| (2, format!("{error}\n{}", usage())))?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(&options.serial, cancellation.clone())?;
    let summary = AndroidDiagnosticsProvider
        .ui_scan(&session, &cancellation, options.max_pages)
        .map_err(|error| {
            map_device_error(
                error,
                &options.serial,
                "扫描 Android 当前页面失败或已安全停止",
            )
        })?;

    println!(
        "当前页面扫描完成：读取 {} 屏，找到 {} 个有唯一标签的标准开关。",
        summary.pages_scanned,
        summary.toggles.len()
    );
    println!(
        "扫描结束：{}。本命令只滚动已核验的当前应用标准列表，不点击开关、不写入设置。",
        if summary.reached_end {
            "已到页面末尾"
        } else {
            "达到页数上限"
        }
    );
    if options.show_content {
        println!("开关状态（内容仅输出到本次终端，不保存）：");
        for toggle in &summary.toggles {
            let state = match toggle.checked {
                Some(true) => "开",
                Some(false) => "关",
                None => "未知",
            };
            println!(
                "  [{} · {}] {}",
                state,
                if toggle.enabled { "可用" } else { "禁用" },
                toggle.label.as_deref().unwrap_or("（无唯一标签）")
            );
        }
        if summary.toggles.is_empty() {
            println!("  （没有可验证标签的标准开关）");
        }
    } else {
        println!("开关标签和状态默认隐藏；如需在终端查看，加 --show-content。");
    }
    if summary.output_truncated {
        println!("部分开关没有唯一标签或达到输出上限，结果不完整。");
    }
    println!(
        "没有输出设备序列号、资源 ID、原始 XML 或滑动坐标；页面文字不会写入日志、报告或备份。"
    );
    Ok(())
}

fn run_window_observe(args: &[String]) -> Result<(), (u8, String)> {
    let mut serial: Option<&str> = None;
    let mut show_owner = false;
    let mut index = 0;
    while index < args.len() {
        if args[index].eq_ignore_ascii_case("--serial") {
            if serial.is_some() {
                return Err((2, "参数 --serial 不能重复。".to_owned()));
            }
            serial = Some(
                args.get(index + 1)
                    .filter(|value| !value.starts_with("--"))
                    .map(String::as_str)
                    .ok_or_else(|| (2, "参数 --serial 缺少设备值。".to_owned()))?,
            );
            index += 2;
        } else if args[index].eq_ignore_ascii_case("--show-owner") {
            if show_owner {
                return Err((2, "参数 --show-owner 不能重复。".to_owned()));
            }
            show_owner = true;
            index += 1;
        } else {
            return Err((2, usage()));
        }
    }
    let serial = serial.ok_or_else(|| (2, usage()))?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    let snapshot = AndroidWindowIdentityProvider
        .observe(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 窗口归属提示失败"))?;

    println!("Android 窗口归属提示（只读诊断）");
    println!(
        "当前焦点窗口：{}",
        window_owner_observation_label(&snapshot.current_focus, show_owner)
    );
    println!(
        "当前焦点应用：{}",
        window_owner_observation_label(&snapshot.focused_app, show_owner)
    );
    println!(
        "此信息不是活动页面或设置页身份证明，不授权导航、点击或设备修改。原始 dumpsys 与设备序列号未输出。{}",
        if show_owner {
            "已按 --show-owner 显示受限包名/组件名。"
        } else {
            "归属详情已隐藏；需要查看时可显式使用 --show-owner。"
        }
    );
    Ok(())
}

fn window_owner_observation_label(
    observation: &AndroidWindowOwnerObservation,
    show_owner: bool,
) -> String {
    match observation {
        AndroidWindowOwnerObservation::NotReported => "系统未报告".to_owned(),
        AndroidWindowOwnerObservation::NoFocus => "当前无焦点".to_owned(),
        AndroidWindowOwnerObservation::Observed(owner) if show_owner => format!(
            "已观测（包：{}；组件：{}）",
            owner.package_name, owner.component_name
        ),
        AndroidWindowOwnerObservation::Observed(_) => "已观测（归属详情已隐藏）".to_owned(),
        AndroidWindowOwnerObservation::Unknown => "无法确认".to_owned(),
    }
}

fn selected_device_session(
    serial: &str,
    cancellation: CancellationToken,
) -> Result<(AndroidDeviceInfo, AndroidDeviceSession), (u8, String)> {
    let adb = adb_provider();
    let devices = adb
        .list_devices(&cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 设备列表失败"))?;
    let device = devices
        .into_iter()
        .find(|device| device.serial == serial)
        .ok_or_else(|| {
            (
                1,
                "未找到指定的已连接设备；请检查显式 --serial 与手机授权状态。".to_owned(),
            )
        })?;
    if device.connection_state != AndroidConnectionState::Device {
        return Err((1, "指定设备尚未连接并授权；未执行检查。".to_owned()));
    }
    let session = AndroidDeviceSession::new(adb, serial.to_owned(), cancellation)
        .map_err(|error| map_device_error(error, serial, "建立 Android 设备会话失败"))?;
    Ok((device, session))
}

fn recipe_match_label(value: AndroidStatusRecipeMatch) -> &'static str {
    match value {
        AndroidStatusRecipeMatch::ExactModel => "精确型号命中",
        AndroidStatusRecipeMatch::SameBrandFallback => "同品牌参考配方",
        AndroidStatusRecipeMatch::Unsupported => "未匹配",
    }
}

fn build_match_label(value: AndroidStatusBuildMatch) -> &'static str {
    match value {
        AndroidStatusBuildMatch::Unspecified => "配方未指定构建版本",
        AndroidStatusBuildMatch::Matched => "命中",
        AndroidStatusBuildMatch::Mismatch => "不匹配",
        AndroidStatusBuildMatch::DeviceVersionUnavailable => "设备构建版本无法确认",
    }
}

fn recipe_implementation_label(value: AndroidStatusRecipeImplementation) -> &'static str {
    match value {
        AndroidStatusRecipeImplementation::DiagnosticOnly => "仅诊断",
        AndroidStatusRecipeImplementation::PartiallyMigrated => "部分迁移",
        AndroidStatusRecipeImplementation::Executable => "已实现",
    }
}

fn unconfirmed_field_label(value: AndroidStatusUnconfirmedField) -> &'static str {
    match value {
        AndroidStatusUnconfirmedField::InputBlocked => "输入拦截状态",
    }
}

fn lock_state_label(value: AndroidDeviceLockState) -> &'static str {
    match value {
        AndroidDeviceLockState::Locked => "是（请机主解锁）",
        AndroidDeviceLockState::Unlocked => "否",
        AndroidDeviceLockState::Unknown => "无法确认",
    }
}

fn parse_channel_preview_options(
    args: &[String],
) -> Result<(String, Vec<(String, String)>), (u8, String)> {
    parse_channel_selection_options(args, true)
}

fn parse_channel_verify_options(
    args: &[String],
) -> Result<(String, Vec<AndroidNotificationChannelVerificationRequest>), (u8, String)> {
    let mut file_path = None;
    let mut selection_args = Vec::with_capacity(args.len());
    let mut index = 0;

    while index < args.len() {
        if args[index].eq_ignore_ascii_case("--file") {
            if file_path.is_some() {
                return Err((2, "参数 --file 不能重复。".to_owned()));
            }
            let Some(path) = args.get(index + 1).filter(|value| !value.starts_with("--")) else {
                return Err((2, "参数 --file 缺少值。".to_owned()));
            };
            if path.trim().is_empty() {
                return Err((2, "参数 --file 不能为空。".to_owned()));
            }
            file_path = Some(path.clone());
            index += 2;
        } else {
            selection_args.push(args[index].clone());
            index += 1;
        }
    }

    let (serial, selected) = parse_channel_selection_options(&selection_args, false)?;
    if let Some(path) = file_path {
        if !selected.is_empty() {
            return Err((
                2,
                "参数 --file 与 --channel 互斥；请只指定一种清单来源。".to_owned(),
            ));
        }
        let requested = parse_notification_channel_verify_file(&path)?;
        Ok((serial, requested))
    } else {
        if selected.is_empty() {
            return Err((
                2,
                "需要 --file <TSV> 或至少一个 --channel PACKAGE:CHANNEL_ID。".to_owned(),
            ));
        }
        let requested = selected
            .into_iter()
            .map(
                |(package_name, channel_id)| AndroidNotificationChannelVerificationRequest {
                    package_name,
                    channel_id,
                    label: String::new(),
                },
            )
            .collect();
        Ok((serial, requested))
    }
}

fn parse_notification_channel_verify_file(
    path: &str,
) -> Result<Vec<AndroidNotificationChannelVerificationRequest>, (u8, String)> {
    let path = validate_notification_channel_verify_file_path(path)?;
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|_| (2, "无法读取指定的通知渠道 TSV 文件。".to_owned()))?;
    if !metadata.is_file()
        || is_reparse_point(&metadata)
        || metadata.len() > MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES as u64
    {
        return Err((2, "通知渠道 TSV 文件无效或超过 1 MiB 限制。".to_owned()));
    }
    let file = std::fs::File::open(&path)
        .map_err(|_| (2, "无法读取指定的通知渠道 TSV 文件。".to_owned()))?;
    let mut bytes = Vec::new();
    file.take(MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| (2, "读取通知渠道 TSV 文件失败。".to_owned()))?;
    if bytes.len() > MAX_NOTIFICATION_CHANNEL_VERIFY_INPUT_BYTES {
        return Err((2, "通知渠道 TSV 文件超过 1 MiB 限制。".to_owned()));
    }

    let text = std::str::from_utf8(&bytes)
        .map_err(|_| (2, "通知渠道 TSV 必须使用 UTF-8 编码。".to_owned()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut requested: Vec<AndroidNotificationChannelVerificationRequest> = Vec::new();
    let mut indexes = HashMap::<(String, String), usize>::new();

    for (line_index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let package_name = fields.next().unwrap_or_default().trim();
        let channel_id = fields.next().unwrap_or_default().trim();
        let channel_name = fields.next().unwrap_or_default().trim();

        if !is_valid_android_channel_package_name(package_name)
            || channel_id.is_empty()
            || channel_id.len() > 512
            || channel_id.chars().any(char::is_control)
            || channel_name.len() > 1024
            || channel_name.chars().any(char::is_control)
        {
            return Err((
                2,
                format!(
                    "通知渠道 TSV 第 {} 行包含无效包名、渠道 ID 或名称。",
                    line_index + 1
                ),
            ));
        }

        let key = (
            package_name.to_ascii_lowercase(),
            channel_id.to_ascii_lowercase(),
        );
        if let Some(existing_index) = indexes.get(&key).copied() {
            let existing = &requested[existing_index];
            if existing.package_name != package_name || existing.channel_id != channel_id {
                return Err((
                    2,
                    format!(
                        "通知渠道 TSV 第 {} 行与已有目标仅大小写不同，无法安全区分。",
                        line_index + 1
                    ),
                ));
            }
            if !channel_name.is_empty() {
                requested[existing_index].label = channel_name.to_owned();
            }
            continue;
        }

        let label = if channel_name.is_empty() {
            channel_id
        } else {
            channel_name
        };
        indexes.insert(key, requested.len());
        requested.push(AndroidNotificationChannelVerificationRequest {
            package_name: package_name.to_owned(),
            channel_id: channel_id.to_owned(),
            label: label.to_owned(),
        });
        if requested.len() > 512 {
            return Err((2, "通知渠道 TSV 不能超过 512 个唯一目标。".to_owned()));
        }
    }

    if requested.is_empty() {
        return Err((2, "通知渠道 TSV 中没有有效的目标记录。".to_owned()));
    }
    Ok(requested)
}

fn validate_notification_channel_verify_file_path(path: &str) -> Result<PathBuf, (u8, String)> {
    let path = PathBuf::from(path);
    if path.as_os_str().is_empty()
        || path
            .file_name()
            .map_or(true, |name| name.to_string_lossy().contains(':'))
    {
        return Err((2, "通知渠道 TSV 必须指向普通文件。".to_owned()));
    }

    let path = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map_err(|_| (2, "无法解析通知渠道 TSV 文件路径。".to_owned()))?
            .join(path)
    };
    let parent = path
        .parent()
        .ok_or_else(|| (2, "通知渠道 TSV 必须位于普通目录中。".to_owned()))?;
    for directory in parent.ancestors() {
        let metadata = std::fs::symlink_metadata(directory)
            .map_err(|_| (2, "通知渠道 TSV 的父目录必须存在且为普通目录。".to_owned()))?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err((
                2,
                "通知渠道 TSV 的父目录不能是符号链接或 Windows 重解析点。".to_owned(),
            ));
        }
    }

    Ok(path)
}

fn is_valid_android_channel_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn parse_channel_selection_options(
    args: &[String],
    require_selection: bool,
) -> Result<(String, Vec<(String, String)>), (u8, String)> {
    let mut serial = None;
    let mut selected = Vec::new();
    let mut selected_set = HashSet::new();
    let mut index = 0;

    while index < args.len() {
        let option = &args[index];
        if option.eq_ignore_ascii_case("--serial") {
            if serial.is_some() {
                return Err((2, "参数 --serial 不能重复。".to_owned()));
            }
            let Some(value) = args.get(index + 1).filter(|value| !value.starts_with("--")) else {
                return Err((2, "参数 --serial 缺少值。".to_owned()));
            };
            if value.trim().is_empty() {
                return Err((2, "参数 --serial 不能为空。".to_owned()));
            }
            serial = Some(value.clone());
            index += 2;
            continue;
        }

        if option.eq_ignore_ascii_case("--channel") {
            index += 1;
            let first_channel = index;
            while index < args.len() && !args[index].starts_with("--") {
                let Some((package, channel_id)) = args[index].split_once(':') else {
                    return Err((
                        2,
                        "频道选择格式无效；请使用 PACKAGE:CHANNEL_ID。".to_owned(),
                    ));
                };
                if package.is_empty()
                    || channel_id.is_empty()
                    || package.trim() != package
                    || channel_id.trim() != channel_id
                    || package.chars().any(char::is_control)
                    || channel_id.chars().any(char::is_control)
                {
                    return Err((
                        2,
                        "频道选择格式无效；请使用 PACKAGE:CHANNEL_ID。".to_owned(),
                    ));
                }
                let selected_channel = (package.to_owned(), channel_id.to_owned());
                if !selected_set.insert(selected_channel.clone()) {
                    return Err((2, "通知渠道选择不能重复。".to_owned()));
                }
                selected.push(selected_channel);
                if selected.len() > 512 {
                    return Err((2, "通知渠道选择不能超过 512 项。".to_owned()));
                }
                index += 1;
            }
            if index == first_channel {
                return Err((2, "参数 --channel 缺少值。".to_owned()));
            }
            continue;
        }

        return Err((2, format!("含有不支持的参数。\n{}", usage())));
    }

    let serial = serial.ok_or_else(|| (2, "缺少必需参数 --serial。".to_owned()))?;
    if require_selection && selected.is_empty() {
        return Err((2, "至少需要一个 --channel PACKAGE:CHANNEL_ID。".to_owned()));
    }
    Ok((serial, selected))
}

fn run_explore(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial", "--output"])?;
    let serial = required_option(&options, "--serial")?;
    let cancellation = cancellation_token();
    let adb = adb_provider();
    let devices = adb
        .list_devices(&cancellation)
        .map_err(|error| map_device_error(error, serial, "读取 Android 设备列表失败"))?;
    let device = devices
        .into_iter()
        .find(|device| device.serial == serial)
        .ok_or_else(|| {
            (
                1,
                "未找到指定的已连接设备；请检查显式 --serial 与手机授权状态。".to_owned(),
            )
        })?;
    let session = AndroidDeviceSession::new(adb, serial.to_owned(), cancellation.clone())
        .map_err(|error| map_device_error(error, serial, "建立 Android 设备会话失败"))?;
    let report = AndroidModelExplorer
        .explore(&session, &device, &cancellation)
        .map_err(|error| map_device_error(error, serial, "只读机型探路失败"))?;
    if let Some(path) = options.get("--output") {
        write_exploration_report(path, &report)?;
    }
    let checked = report
        .toggles
        .iter()
        .filter(|toggle| toggle.checked)
        .count();
    let enabled = report
        .toggles
        .iter()
        .filter(|toggle| toggle.enabled)
        .count();
    println!(
        "只读机型探路完成：{} {} · Android {} · {}×{}；发现 {} 个开关（{} 个可操作，{} 个已勾选）。",
        report.brand,
        report.model,
        report.android_release,
        report.screen_width,
        report.screen_height,
        report.toggles.len(),
        enabled,
        checked
    );
    println!("报告不含序列号、页面文字、控件 ID、通知正文或原始页面结构；未生成可执行配方。");
    if options.contains_key("--output") {
        println!("脱敏探路报告已写入指定的新文件；已有文件不会覆盖。");
    }
    Ok(())
}

fn write_exploration_report(
    path: &str,
    report: &AndroidExplorationReport,
) -> Result<(), (u8, String)> {
    report
        .validate()
        .map_err(|_| (1, "探路报告未通过受限数据校验；没有写入文件。".to_owned()))?;
    let bytes = serde_json::to_vec_pretty(report)
        .map_err(|_| (1, "探路报告无法编码为 JSON；没有写入文件。".to_owned()))?;
    if bytes.len() > MAX_EXPLORATION_REPORT_OUTPUT_BYTES {
        return Err((1, "探路报告超过 1 MiB 输出限制；没有写入文件。".to_owned()));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| {
            (
                1,
                "无法创建指定输出文件；若文件已存在，不会覆盖。".to_owned(),
            )
        })?;
    if file.write_all(&bytes).is_err() {
        let _ = file.set_len(0);
        let _ = file.sync_all();
        return Err((1, "写入探路报告失败；已尝试清空新建文件。".to_owned()));
    }
    if file.sync_all().is_err() {
        let _ = file.set_len(0);
        let _ = file.sync_all();
        return Err((1, "探路报告未能可靠写入；已尝试清空新建文件。".to_owned()));
    }
    Ok(())
}

fn run_backup(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    match action.to_ascii_lowercase().as_str() {
        "list" if args.len() == 1 => {
            let backups = AndroidBackupProvider::new()
                .list()
                .map_err(|error| (1, format!("读取 Android 本机备份列表失败：{error}")))?;
            if backups.is_empty() {
                println!("没有 Android 状态备份。");
                return Ok(());
            }
            for backup in backups {
                println!(
                    "{} · Android {} · {} 项 · {}",
                    backup.model, backup.android_release, backup.entry_count, backup.backup_id
                );
            }
            Ok(())
        }
        "legacy-discover" if args.len() == 1 => run_legacy_backup_discovery(),
        "export" => run_backup_export(&args[1..]),
        "delete" => run_backup_delete(&args[1..]),
        "inspect" => run_backup_inspect(&args[1..]),
        "create" => run_backup_create(&args[1..]),
        "restore" => run_backup_restore(&args[1..]),
        _ => Err((2, usage())),
    }
}

fn run_legacy_backup_discovery() -> Result<(), (u8, String)> {
    let discovery = AndroidBackupProvider::new()
        .discover_legacy_backups(&cancellation_token())
        .map_err(|_| {
            (
                1,
                "无法安全检查旧版 Android 备份；未读取备份内容或修改文件。".to_owned(),
            )
        })?;

    println!("旧版 Android 清理工具备份只读发现");
    println!("位置：AndroidAdCleaner 用户备份目录");
    if !discovery.legacy_root_present {
        println!("目录状态：未发现旧版备份目录");
    } else if discovery.scan_limited {
        println!("目录状态：达到扫描上限或发现目录变化，计数可能不完整");
    } else {
        println!("目录状态：有界只读检查完成");
    }
    println!(
        "识别的普通备份目录：{}；识别的普通备份文件：{}",
        discovery.recognized_backup_directories, discovery.recognized_regular_files
    );
    println!("只按目录名、文件名和文件类型计数；未读取内容、未核验设备绑定，不可直接用于恢复。未导入、移动或删除任何文件。");
    Ok(())
}

fn run_backup_export(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--id", "--output"])?;
    let backup_id = required_option(&options, "--id")?;
    let output = PathBuf::from(required_option(&options, "--output")?);
    if !output.is_absolute() {
        return Err((
            2,
            "Android 备份导出路径必须是绝对路径；未写入文件。".to_owned(),
        ));
    }
    let backup = WindowsAndroidBackupStore
        .list()
        .map_err(|_| (1, "读取 Android 本机备份索引失败；未导出文件。".to_owned()))?
        .into_iter()
        .find(|backup| backup.backup_id == backup_id)
        .ok_or_else(|| (1, "指定备份不在有效本机备份索引中；未导出文件。".to_owned()))?;

    println!("Android 本机备份 JSON 导出");
    println!("备份 ID：{}", backup.backup_id);
    println!(
        "型号 {} · Android {} · {} 条记录",
        backup.model, backup.android_release, backup.entry_count
    );
    println!("导出内容包含设备型号、系统版本、应用/组件标识与状态、备份设置值及设备身份摘要；不含明文序列号。请谨慎保存，不要公开分享。");
    println!("目标文件必须不存在；本命令不会覆盖已有文件。");

    WindowsAndroidBackupStore
        .export_json(&backup.backup_id, &output)
        .map_err(|error| (1, format!("Android 备份导出失败；未覆盖已有文件：{error}")))?;
    println!("已导出经过校验的 Android 本机备份 JSON；没有连接或修改手机。");
    Ok(())
}

fn run_backup_delete(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--id", "--confirm"])?;
    let backup_id = required_option(&options, "--id")?;
    let store = WindowsAndroidBackupStore;
    let backup = store
        .list()
        .map_err(|_| (1, "读取 Android 本机备份索引失败；未删除记录。".to_owned()))?
        .into_iter()
        .find(|backup| backup.backup_id == backup_id)
        .ok_or_else(|| {
            (
                1,
                "指定备份不在有效本机备份索引中；未删除任何文件。".to_owned(),
            )
        })?;

    println!("Android 本机备份永久删除预览");
    println!(
        "备份 ID：{} · 型号 {} · Android {} · {} 项 · 创建时间 Unix 毫秒 {}",
        backup.backup_id,
        backup.model,
        backup.android_release,
        backup.entry_count,
        backup.created_at_unix_ms
    );
    println!("此操作不可撤销，只删除本机备份记录，不连接或修改手机。含清单以外文件或重解析点的目录会被拒绝，且不会递归删除。");
    if !confirm_backup_delete_after_preview(&options)? {
        return Ok(());
    }

    store.delete(backup_id).map_err(|error| {
        (
            1,
            format!("删除 Android 本机备份失败；未执行递归删除：{error}"),
        )
    })?;
    let remaining = store.list().map_err(|_| {
        (
            1,
            "备份删除命令已返回，但无法重新读取索引确认结果；请重新检查本机备份。".to_owned(),
        )
    })?;
    if remaining.iter().any(|item| item.backup_id == backup_id) {
        return Err((
            1,
            "删除后刷新索引仍发现相同备份 ID；请重新检查本机备份状态。".to_owned(),
        ));
    }
    println!("本机 Android 备份已删除，并已复核其不在有效索引中；手机未修改。");
    Ok(())
}

fn run_backup_restore(args: &[String]) -> Result<(), (u8, String)> {
    let Some(scope) = args.first() else {
        return Err((2, usage()));
    };
    let mut apply_requested = false;
    let mut option_args = Vec::with_capacity(args.len().saturating_sub(1));
    for argument in &args[1..] {
        if argument.eq_ignore_ascii_case("--apply") {
            if apply_requested {
                return Err((2, "参数 --apply 不能重复。".to_owned()));
            }
            apply_requested = true;
        } else {
            option_args.push(argument.clone());
        }
    }

    let options = parse_options(&option_args, &["--serial", "--backup"])?;
    let serial = required_option(&options, "--serial")?;
    let backup_id = required_option(&options, "--backup")?;
    let mut delegated_args = vec![
        "restore".to_owned(),
        "--serial".to_owned(),
        serial.to_owned(),
        "--backup".to_owned(),
        backup_id.to_owned(),
    ];
    if apply_requested {
        // Reuse the existing domain-specific exact-phrase gate after the preview.
        delegated_args.push("--confirm".to_owned());
    }

    match scope.to_ascii_lowercase().as_str() {
        "components" => run_cleanup(&delegated_args),
        "quickapp" => run_quick_app(&delegated_args),
        "stay-awake" => run_backup_restore_stay_awake(serial, backup_id, apply_requested),
        _ => Err((
            2,
            "恢复范围仅支持 components、quickapp 或 stay-awake；其他设置没有通用自动恢复入口。"
                .to_owned(),
        )),
    }
}

fn run_backup_restore_stay_awake(
    serial: &str,
    backup_id: &str,
    apply_requested: bool,
) -> Result<(), (u8, String)> {
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    let provider = AndroidFinalizeProvider;
    let backups = AndroidBackupProvider::new();
    let plan = provider
        .plan_stay_awake_restore(&session, backup_id, &backups, &cancellation)
        .map_err(|error| map_device_error(error, serial, "生成插电常亮恢复预览失败"))?;

    println!("Android 插电常亮独立恢复预览");
    println!("目标设备：已由显式 --serial 绑定（序列号隐藏）。");
    println!("同设备来源备份：{}", plan.source_backup_id());
    println!(
        "插电常亮：当前值 {} → 恢复为备份值 {}。",
        plan.expected_stay_on(),
        plan.desired_stay_on()
    );
    println!("确认后先创建执行前备份，再写入并复读该设置；不会发送 HOME 或恢复其他设置。");
    if !apply_requested {
        println!("仅显示预览。确认执行时追加 --apply，并在交互终端输入精确确认短语。");
        return Ok(());
    }

    let mut confirmation_options = HashMap::new();
    confirmation_options.insert("--confirm".to_owned(), String::new());
    if !confirm_after_preview(
        &confirmation_options,
        ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
    )? {
        return Ok(());
    }

    let result = provider
        .apply_stay_awake_restore(
            &session,
            &plan,
            ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
            &backups,
            &cancellation,
        )
        .map_err(|error| map_device_error(error, serial, "恢复插电常亮失败"))?;
    println!(
        "插电常亮已恢复并复读为 {}；未发送 HOME。",
        result.restored_stay_on
    );
    if let Some(backup_id) = result.pre_restore_backup_id {
        println!("执行前备份已保留：{backup_id}");
    } else {
        println!("插电常亮已是目标值，无需创建回滚备份。");
    }
    Ok(())
}

fn run_backup_create(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial", "--confirm"])?;
    let serial = required_option(&options, "--serial")?;
    let cancellation = cancellation_token();
    let (_device, session) = selected_device_session(serial, cancellation.clone())?;
    let scanner = AndroidCleanupScanner;
    let preview_components = scanner
        .scan_components(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "读取备份预览状态失败"))?;
    let mut preview_entries = android_backup_entries_from_components(&preview_components);
    let preview_component_count = preview_entries.len();
    let backups = AndroidBackupProvider::new();
    let msa_network_supported = backups
        .capture_supported_msa_network_state(&session, &mut preview_entries)
        .map_err(|error| map_device_error(error, serial, "读取 MSA 联网备份预览失败"))?;
    let has_msa_package = preview_components.iter().any(|component| {
        component.suspension_supported
            && matches!(
                component.state,
                AndroidObservedState::Enabled | AndroidObservedState::Suspended
            )
            && (component
                .package_name
                .eq_ignore_ascii_case("com.miui.systemAdSolution")
                || component
                    .package_name
                    .eq_ignore_ascii_case("com.miui.msa.global"))
    });

    println!("Android 本机状态备份预览");
    println!("目标设备：已由显式 --serial 绑定（序列号隐藏）。");
    println!(
        "可安全记录的固定组件挂起状态：{} 项",
        preview_component_count
    );
    if has_msa_package {
        println!(
            "MSA 原联网策略：{}。",
            if msa_network_supported {
                "接口可用，将读取并纳入本机备份"
            } else {
                "系统接口不完整，备份只包含组件挂起状态"
            }
        );
    }
    for component in preview_components.iter().filter(|component| {
        component.suspension_supported
            && matches!(
                component.state,
                AndroidObservedState::Enabled | AndroidObservedState::Suspended
            )
    }) {
        let state = match component.state {
            AndroidObservedState::Enabled => "未挂起",
            AndroidObservedState::Suspended => "已挂起",
            AndroidObservedState::Disabled | AndroidObservedState::Unknown => continue,
        };
        let display_name = component
            .display_name
            .chars()
            .filter(|character| !character.is_control())
            .collect::<String>();
        println!("  · {}：{}", display_name, state);
    }
    let unsupported_count = preview_components
        .iter()
        .filter(|component| !component.suspension_supported)
        .count();
    let disabled_count = preview_components
        .iter()
        .filter(|component| {
            component.suspension_supported && component.state == AndroidObservedState::Disabled
        })
        .count();
    let unknown_count = preview_components
        .iter()
        .filter(|component| {
            component.suspension_supported && component.state == AndroidObservedState::Unknown
        })
        .count();
    println!(
        "已跳过：未验证/不支持 {} 项，已停用 {} 项，状态未知 {} 项。",
        unsupported_count, disabled_count, unknown_count
    );
    println!("备份仅写入当前 Windows 用户的 AntiDefender/Android/backups 目录。确认后 provider 才会读取固定的插电常亮设置；预览不显示该值，OEM 无法返回有效的 0–7 数值时会跳过此项，具体记录数以创建结果为准。");
    println!("不会保存应用数据、任意系统设置、通知渠道详情或通知正文；支持时仅额外记录 Xiaomi MSA 的包级联网允许状态。设备序列号仅用于本机绑定摘要，不写入快照。状态在预览确认后如有变化，将拒绝创建。");
    if !confirm_backup_creation_after_preview(&options)? {
        return Ok(());
    }

    let current_components = scanner
        .scan_components(&session, &cancellation)
        .map_err(|error| map_device_error(error, serial, "确认备份状态时重新扫描失败"))?;
    let mut current_entries = android_backup_entries_from_components(&current_components);
    backups
        .capture_supported_msa_network_state(&session, &mut current_entries)
        .map_err(|error| map_device_error(error, serial, "确认 MSA 联网状态时读取失败"))?;
    if current_entries != preview_entries {
        return Err((
            1,
            "确认后手机组件状态与预览不同；未创建备份，请重新运行命令查看新预览。".to_owned(),
        ));
    }

    let manifest = backups
        .create(
            &session,
            AndroidBackupRequest {
                entries: current_entries,
            },
            &cancellation,
        )
        .map_err(|_| {
            (
                1,
                "创建 Android 本机状态备份失败；未输出本地路径或清单内容。".to_owned(),
            )
        })?;
    let global_setting_count = manifest
        .entries
        .iter()
        .filter(|entry| matches!(entry, AndroidBackupEntry::GlobalSetting { .. }))
        .count();
    let network_entry_count = manifest
        .entries
        .iter()
        .filter(|entry| matches!(entry, AndroidBackupEntry::PackageNetworkAccess { .. }))
        .count();
    println!(
        "本机备份已创建：{} · 型号 {} · Android {} · {} 项（固定组件 {} 项，MSA 联网 {} 项，全局设置 {} 项）。",
        manifest.backup_id,
        manifest.model,
        manifest.android_release,
        manifest.entries.len(),
        preview_entries.len(),
        network_entry_count,
        global_setting_count
    );
    println!("本命令只创建本机状态快照，没有修改手机。可用 `android backup inspect --id {}` 查看受限类型计数。", manifest.backup_id);
    Ok(())
}

fn android_backup_entries_from_components(
    components: &[AndroidCleanupComponent],
) -> Vec<AndroidBackupEntry> {
    components
        .iter()
        .filter(|component| {
            component.suspension_supported
                && matches!(
                    component.state,
                    AndroidObservedState::Enabled | AndroidObservedState::Suspended
                )
        })
        .map(|component| AndroidBackupEntry::PackageSuspension {
            package_name: component.package_name.clone(),
            suspended: component.state == AndroidObservedState::Suspended,
        })
        .collect()
}

fn confirm_backup_creation_after_preview(
    options: &HashMap<String, String>,
) -> Result<bool, (u8, String)> {
    if !options.contains_key("--confirm") {
        println!("未提供 --confirm；未写入本机备份，手机未修改。");
        return Ok(false);
    }
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        println!("标准输入不是交互终端；未写入本机备份，手机未修改。");
        return Err((
            2,
            "提供了 --confirm，但标准输入不是交互终端；未创建本机备份。".to_owned(),
        ));
    }
    println!("精确确认短语：{ANDROID_BACKUP_CREATE_CONFIRMATION}");
    print!("请完整输入该短语以创建本机备份：");
    let _ = io::stdout().flush();
    let mut input = String::new();
    match stdin.read_line(&mut input) {
        Ok(_)
            if input.trim_end_matches(|character| character == '\r' || character == '\n')
                == ANDROID_BACKUP_CREATE_CONFIRMATION =>
        {
            Ok(true)
        }
        _ => {
            println!("确认短语不匹配或无法读取；未写入本机备份，手机未修改。");
            Err((2, "确认短语不匹配或无法读取；未创建本机备份。".to_owned()))
        }
    }
}

fn confirm_backup_delete_after_preview(
    options: &HashMap<String, String>,
) -> Result<bool, (u8, String)> {
    if !options.contains_key("--confirm") {
        println!("未提供 --confirm；仅显示预览，本机备份未删除。");
        return Ok(false);
    }
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        println!("标准输入不是交互终端；本机备份未删除。");
        return Err((
            2,
            "提供了 --confirm，但标准输入不是交互终端；本机备份未删除。".to_owned(),
        ));
    }
    println!("精确确认短语：{ANDROID_BACKUP_DELETE_CONFIRMATION}");
    print!("请完整输入该短语以永久删除此本机备份：");
    let _ = io::stdout().flush();
    let mut input = String::new();
    match stdin.read_line(&mut input) {
        Ok(_)
            if input.trim_end_matches(|character| character == '\r' || character == '\n')
                == ANDROID_BACKUP_DELETE_CONFIRMATION =>
        {
            Ok(true)
        }
        _ => {
            println!("确认短语不匹配或无法读取；本机备份未删除。");
            Err((2, "确认短语不匹配或无法读取；本机备份未删除。".to_owned()))
        }
    }
}

fn run_backup_inspect(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--id", "--serial"])?;
    let backup_id = required_option(&options, "--id")?;
    let provider = AndroidBackupProvider::new();
    let manifest = provider.inspect(backup_id).map_err(|_| {
        (
            1,
            "读取 Android 备份详情失败；未输出本地路径或清单内容。".to_owned(),
        )
    })?;

    let mut ui_toggle_count = 0usize;
    let mut notification_channel_count = 0usize;
    let mut package_suspension_count = 0usize;
    let mut package_network_count = 0usize;
    let mut quick_app_service_count = 0usize;
    let mut global_setting_count = 0usize;
    for entry in &manifest.entries {
        match entry {
            AndroidBackupEntry::UiToggle { .. } => ui_toggle_count += 1,
            AndroidBackupEntry::NotificationChannel { .. } => notification_channel_count += 1,
            AndroidBackupEntry::PackageSuspension { .. } => package_suspension_count += 1,
            AndroidBackupEntry::PackageNetworkAccess { .. } => package_network_count += 1,
            AndroidBackupEntry::QuickAppService { .. } => quick_app_service_count += 1,
            AndroidBackupEntry::GlobalSetting { .. } => global_setting_count += 1,
        }
    }

    println!("Android 备份只读检查");
    println!("备份 ID：{}", manifest.backup_id);
    println!(
        "型号：{} · Android {}",
        manifest.model, manifest.android_release
    );
    println!("记录总数：{}", manifest.entries.len());

    if let Some(serial) = options.get("--serial") {
        let cancellation = cancellation_token();
        let (_device, session) = selected_device_session(serial, cancellation.clone())?;
        provider
            .verify_device(&session, backup_id, &cancellation)
            .map_err(|error| map_device_error(error, serial, "核对备份设备绑定失败"))?;
        println!("设备绑定：与指定设备匹配；序列号未输出。");
    } else {
        println!("设备绑定：未核对；如需比较当前设备，请显式提供 --serial。");
    }

    println!("界面开关记录：{ui_toggle_count} 项；当前没有通用 CLI 自动恢复入口。");
    println!(
        "通知渠道记录：{notification_channel_count} 项；可通过 android channels restore 专用预览流程恢复启用状态，不恢复重要性等级。"
    );
    println!(
        "组件挂起记录：{package_suspension_count} 项；可通过 android cleanup restore 专用预览流程检查。"
    );
    println!("组件联网策略记录：{package_network_count} 项；随 MSA 组件挂起状态共同恢复。\n");
    println!(
        "快应用服务记录：{quick_app_service_count} 项；可通过 android quickapp restore 专用预览流程检查。"
    );
    println!(
        "全局设置记录：{global_setting_count} 项；插电常亮值可由专用备份恢复入口单独恢复。android finalize finish 仍是另外一个会发送 HOME 的收尾流程。"
    );
    println!("类型计数不显示包名、渠道 ID、目标值、设备序列号或本地文件路径。");
    println!("以上只检查备份元数据；不修改设备，也不保证各专用恢复计划当前可执行。");
    Ok(())
}

fn run_finalize(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    match action.to_ascii_lowercase().as_str() {
        "finish" => {
            let options = parse_options(&args[1..], &["--serial", "--backup", "--confirm"])?;
            let serial = required_option(&options, "--serial")?;
            let backup_id = required_option(&options, "--backup")?;
            let cancellation = cancellation_token();
            let session = device_session_with_token(serial, cancellation.clone())?;
            let provider = AndroidFinalizeProvider;
            let backups = AndroidBackupProvider::new();
            let plan = provider
                .plan_finish(&session, backup_id, &backups, &cancellation)
                .map_err(|error| map_device_error(error, serial, "生成 Android 收尾预览失败"))?;

            println!("Android 收尾预览");
            println!(
                "备份来源：{}（已验证为当前设备备份）",
                plan.source_backup_id()
            );
            println!(
                "插电常亮：当前值 {} → 恢复为备份值 {}。",
                plan.expected_stay_on(),
                plan.desired_stay_on()
            );
            println!(
                "确认后会先保留收尾前备份，再发送固定 HOME 按键事件。桌面前台状态不会被读取验证。"
            );
            if !confirm_after_preview(&options, ANDROID_FINISH_CONFIRMATION)? {
                return Ok(());
            }

            let result = provider
                .apply_finish(
                    &session,
                    &plan,
                    ANDROID_FINISH_CONFIRMATION,
                    &backups,
                    &cancellation,
                )
                .map_err(|error| map_device_error(error, serial, "Android 收尾操作失败"))?;
            println!("插电常亮已恢复并复核为 {}。", result.restored_stay_on);
            println!("HOME 按键事件已发送；未确认桌面前台状态。");
            if let Some(backup_id) = result.pre_finish_backup_id {
                println!("收尾前备份已保留：{backup_id}");
            } else {
                println!("插电常亮已是目标值，无需收尾前设置回滚备份。");
            }
            match result.developer_options_enabled {
                Some(true) => {
                    println!(
                        "开发者选项仍开启；若不再继续排查或重试，建议关闭开发者选项和 USB 调试。"
                    );
                    println!(
                        "部分银行、支付或游戏 App 可能因此提醒或拒绝运行；关闭后也能避免他人将手机接入电脑后使用 USB 调试连接。"
                    );
                    println!(
                        "手机上：设置 → 搜索「开发者选项」→ 关闭页面最上方的总开关。关闭后不会撤销本次已完成的改动。"
                    );
                    println!(
                        "电脑上：核对后可运行 antidefender-cli android finalize dev-off --serial <SERIAL> --confirm，并按提示输入确认短语。"
                    );
                }
                Some(false) => println!("开发者选项当前已关闭。"),
                None => println!("无法确认开发者选项状态。"),
            }
            Ok(())
        }
        "dev-off" => {
            let options = parse_options(&args[1..], &["--serial", "--confirm"])?;
            let serial = required_option(&options, "--serial")?;
            let cancellation = cancellation_token();
            let session = device_session_with_token(serial, cancellation.clone())?;
            let provider = AndroidFinalizeProvider;
            let plan = provider
                .plan_dev_off(&session, &cancellation)
                .map_err(|error| {
                    map_device_error(error, serial, "生成 Android 调试关闭预览失败")
                })?;

            println!("Android 开发者选项关闭预览");
            println!(
                "开发者选项：{} → 关闭",
                enabled_label(plan.development_options_enabled())
            );
            println!(
                "USB 调试：{} → 关闭（最后执行，可能立即断开电脑连接）",
                enabled_label(plan.usb_debugging_enabled())
            );
            println!(
                "无线调试：{} → 关闭",
                enabled_label(plan.wireless_debugging_enabled())
            );
            println!("关闭后需要在手机上重新开启相应设置才能恢复 ADB 连接。");
            if !plan.has_changes() {
                println!("三个目标设置都已关闭；设备未修改。");
                return Ok(());
            }
            if !confirm_after_preview(&options, ANDROID_DEV_OFF_CONFIRMATION)? {
                return Ok(());
            }

            let result = provider
                .apply_dev_off(&session, &plan, ANDROID_DEV_OFF_CONFIRMATION, &cancellation)
                .map_err(|error| map_device_error(error, serial, "Android 调试关闭失败"))?;
            println!(
                "无线调试：{}。",
                if result.wireless_debugging_disabled {
                    "已关闭或原本已关闭"
                } else {
                    "未确认关闭"
                }
            );
            println!(
                "开发者选项：{}。",
                if result.development_options_disabled {
                    "已关闭或原本已关闭"
                } else {
                    "未确认关闭"
                }
            );
            match result.usb_debugging_state {
                AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight => {
                    println!("USB 调试：执行前已关闭。")
                }
                AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite => {
                    println!("USB 调试：关闭后复读确认已关闭。")
                }
                AndroidUsbDebuggingShutdownState::StillEnabled => {
                    println!("USB 调试：复读后仍为开启，操作未完全完成。");
                    return Err((1, "Android USB 调试仍处于开启状态。".to_owned()));
                }
                AndroidUsbDebuggingShutdownState::ConnectionUnavailableUnconfirmed => {
                    println!("USB 调试：连接已不可用，无法复读确认关闭状态。结果未知。");
                    return Err((
                        1,
                        "Android USB 调试关闭状态无法确认；请在手机上检查。".to_owned(),
                    ));
                }
            }
            Ok(())
        }
        _ => Err((2, usage())),
    }
}

fn run_quick_app(args: &[String]) -> Result<(), (u8, String)> {
    // Upstream `run.py -s <SERIAL> quickapp` defaults to a read-only check.
    // In the Rust CLI, preserve that default when the explicit serial is the first argument.
    if args
        .first()
        .is_some_and(|argument| argument.eq_ignore_ascii_case("--serial"))
    {
        return run_quick_app_check(args);
    }
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    let action = action.to_ascii_lowercase();
    match action.as_str() {
        "check" | "list" => run_quick_app_check(&args[1..]),
        "usage" => run_quick_app_usage(&args[1..]),
        "status" => {
            let options = parse_options(&args[1..], &["--serial"])?;
            let serial = required_option(&options, "--serial")?;
            let session = device_session(serial)?;
            let state = AndroidQuickAppServiceProvider
                .inspect(&session)
                .map_err(|error| map_device_error(error, serial, "读取快应用状态失败"))?;
            println!("{}。未修改设备。", state.label());
            Ok(())
        }
        "disable" => {
            let options = parse_options(&args[1..], &["--serial", "--confirm"])?;
            let serial = required_option(&options, "--serial")?;
            let cancellation = cancellation_token();
            let session = device_session_with_token(serial, cancellation.clone())?;
            let provider = AndroidQuickAppServiceProvider;
            let plan = provider
                .plan_disable(&session, &cancellation)
                .map_err(|error| map_device_error(error, serial, "生成快应用关闭预览失败"))?;
            if plan.force_stop_required() {
                println!(
                    "预览：关闭 Vivo/iQOO 服务开关，并在复核后 force-stop 固定包 com.vivo.hybrid。"
                );
            } else {
                println!("预览：服务开关已关闭，无需写入或 force-stop。");
            }
            if !plan.requires_confirmation() {
                println!("目标状态已满足；设备未修改。");
                return Ok(());
            }
            if !confirm_after_preview(&options, ANDROID_QUICKAPP_SERVICE_CONFIRMATION)? {
                return Ok(());
            }
            let result = provider
                .apply_plan(
                    &session,
                    &plan,
                    ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
                    &AndroidBackupProvider::new(),
                    &cancellation,
                )
                .map_err(|error| map_device_error(error, serial, "快应用服务关闭失败"))?;
            print_quick_app_result(&result);
            quick_app_exit_status(&result)
        }
        "restore" => {
            let options = parse_options(
                &args[1..],
                &["--serial", "--backup", "--legacy-file", "--confirm"],
            )?;
            let serial = required_option(&options, "--serial")?;
            let restore_source = parse_quick_app_restore_source(&options)?;
            let cancellation = cancellation_token();
            let legacy_source = match restore_source {
                QuickAppRestoreSource::LegacyFile(path) => Some(
                    WindowsAndroidBackupStore
                        .read_legacy_quickapp_setting_backup(Path::new(path), serial, &cancellation)
                        .map_err(|error| (1, error.to_string()))?,
                ),
                QuickAppRestoreSource::RustBackup(_) => None,
            };
            let session = device_session_with_token(serial, cancellation.clone())?;
            let provider = AndroidQuickAppServiceProvider;
            let backups = AndroidBackupProvider::new();
            let plan = match (restore_source, legacy_source.as_ref()) {
                (QuickAppRestoreSource::LegacyFile(_), Some(source)) => {
                    provider.plan_restore_legacy(&session, source, &cancellation)
                }
                (QuickAppRestoreSource::RustBackup(backup_id), None) => {
                    provider.plan_restore(&session, backup_id, &backups, &cancellation)
                }
                _ => return Err((1, "快应用恢复来源校验状态异常；未修改设备。".to_owned())),
            };
            let plan =
                plan.map_err(|error| map_device_error(error, serial, "生成快应用恢复预览失败"))?;
            println!(
                "预览：恢复快应用服务开关为{}。",
                if plan.desired_enabled() {
                    "开启"
                } else {
                    "关闭"
                }
            );
            if legacy_source.is_some() {
                println!("恢复来源：已校验的用户指定旧版备份；原文件会保留。")
            } else {
                println!("恢复来源：已验证为当前设备的 Rust 备份。")
            }
            if plan.force_stop_required() {
                println!("目标为关闭；确认后还会 force-stop 固定包 com.vivo.hybrid。");
            }
            if !plan.requires_confirmation() {
                println!("目标状态已满足；设备未修改。");
                return Ok(());
            }
            if !confirm_after_preview(&options, ANDROID_QUICKAPP_SERVICE_CONFIRMATION)? {
                return Ok(());
            }
            let result = match (restore_source, legacy_source.as_ref()) {
                (QuickAppRestoreSource::LegacyFile(_), Some(source)) => provider.apply_legacy_plan(
                    &session,
                    &plan,
                    source,
                    ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
                    &backups,
                    &cancellation,
                ),
                (QuickAppRestoreSource::RustBackup(_), None) => provider.apply_plan(
                    &session,
                    &plan,
                    ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
                    &backups,
                    &cancellation,
                ),
                _ => return Err((1, "快应用恢复来源校验状态异常；未修改设备。".to_owned())),
            }
            .map_err(|error| map_device_error(error, serial, "快应用服务恢复失败"))?;
            print_quick_app_result(&result);
            quick_app_exit_status(&result)
        }
        _ => Err((2, usage())),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum QuickAppRestoreSource<'a> {
    RustBackup(&'a str),
    LegacyFile(&'a str),
}

fn parse_quick_app_restore_source(
    options: &HashMap<String, String>,
) -> Result<QuickAppRestoreSource<'_>, (u8, String)> {
    match (
        options.get("--backup").map(String::as_str),
        options.get("--legacy-file").map(String::as_str),
    ) {
        (Some(backup_id), None) => Ok(QuickAppRestoreSource::RustBackup(backup_id)),
        (None, Some(path)) => Ok(QuickAppRestoreSource::LegacyFile(path)),
        _ => Err((
            2,
            "必须且只能提供 --backup <ID> 或 --legacy-file <PATH> 其中一个。".to_owned(),
        )),
    }
}

fn run_quick_app_usage(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let quick_apps = quick_app_policy_entries()?;
    let cancellation = cancellation_token();
    let session = device_session_with_token(serial, cancellation.clone())?;
    let report = AndroidCleanupScanner
        .inspect_quick_app_usage(&session, &cancellation)
        .map_err(|_| {
            (
                1,
                "快应用使用统计读取失败或结果未知；未保存设备输出。".to_owned(),
            )
        })?;
    if cancellation.is_cancelled() {
        return Err((130, "快应用使用统计查询已取消；结果未知。".to_owned()));
    }

    println!("固定快应用清单使用事件；只读，不显示原始输出，也不写入文件、报告或持久日志。");
    for (package_name, display_name, _) in &quick_apps {
        let count = report
            .items
            .iter()
            .find(|item| item.package_name.as_str() == package_name.as_str())
            .and_then(|item| item.activity_resumed_count);
        match count {
            Some(count) => println!("{display_name}：{count} 次 ACTIVITY_RESUMED 事件"),
            None => println!("{display_name}：未知（没有匹配的使用事件）"),
        }
    }
    if !report.has_observed_events() {
        println!("本次没有匹配到任何目标事件；未将其解释为 0 次使用。");
        return Err((
            1,
            "没有匹配到可确认的快应用使用事件；所有目标状态未知。".to_owned(),
        ));
    }
    Ok(())
}

fn run_quick_app_check(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args, &["--serial"])?;
    let serial = required_option(&options, "--serial")?;
    let session = device_session(serial)?;
    let scanner = AndroidCleanupScanner;
    let components = scanner
        .scan_components(&session, &cancellation_token())
        .map_err(|error| map_device_error(error, serial, "读取快应用组件状态失败"))?;
    let quick_apps = quick_app_policy_entries()?;
    let hap_handler_recognition = scanner
        .quick_app_policy_package_names()
        .map(|packages| AndroidQuickAppServiceProvider.inspect_hap_handler(&session, &packages))
        .unwrap_or(AndroidQuickAppHandlerRecognition::Unknown);

    println!("固定快应用清单只读检查；不读取使用统计。状态按名称展示，不输出原始包名。");
    for (package_name, display_name, brand_family) in &quick_apps {
        let observed = components.iter().find(|component| {
            component.kind == AndroidCleanupComponentKind::QuickApp
                && component.package_name.eq_ignore_ascii_case(package_name)
        });
        if let Some(component) = observed {
            println!(
                "{} · {} · 安装：已安装 · 挂起：{} · 运行：{} · 策略：{}",
                display_name,
                brand_family,
                quick_app_suspension_label(component.state),
                quick_app_running_label(component.running),
                component_eligibility_label(component)
            );
        } else {
            println!(
                "{} · {} · 安装：未安装（未出现在已验证包清单） · 挂起：不适用 · 运行：不适用",
                display_name, brand_family
            );
        }
    }
    println!(
        "仅检查固定策略清单中的 {} 个快应用目标；未输出设备序列号、原始包名、完整应用清单或使用统计。",
        quick_apps.len()
    );
    println!(
        "hap:// 快应用链接入口：{}。仅识别固定清单；不表示广告已被阻止或链接已打开。",
        hap_handler_recognition.label()
    );
    Ok(())
}

fn quick_app_policy_entries() -> Result<Vec<(String, String, String)>, (u8, String)> {
    component_policy_entries("quick_app")
}

fn component_policy_entries(kind: &str) -> Result<Vec<(String, String, String)>, (u8, String)> {
    if !matches!(kind, "system_ads" | "quick_app") {
        return Err((1, "固定 Android 组件类型无效。".to_owned()));
    }
    let policy: serde_json::Value = serde_json::from_str(ANDROID_PACKAGE_POLICY).map_err(|_| {
        (
            1,
            "固定 Android 组件策略无法读取；未输出设备状态。".to_owned(),
        )
    })?;
    let entries = policy
        .get("components")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| (1, "固定 Android 组件策略结构无效。".to_owned()))?;
    let mut components = Vec::new();
    for entry in entries {
        if entry.get("kind").and_then(serde_json::Value::as_str) != Some(kind) {
            continue;
        }
        let package_name = entry
            .get("packageName")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty());
        let display_name = entry
            .get("displayName")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty());
        let brand_family = entry
            .get("brandFamily")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty());
        let (Some(package_name), Some(display_name), Some(brand_family)) =
            (package_name, display_name, brand_family)
        else {
            return Err((1, "固定 Android 组件策略含有无效条目。".to_owned()));
        };
        components.push((
            package_name.to_owned(),
            display_name.to_owned(),
            brand_family.to_owned(),
        ));
    }
    if components.is_empty() || components.len() > 128 {
        return Err((1, "固定 Android 组件策略条目数无效。".to_owned()));
    }
    Ok(components)
}

fn system_ad_suspension_label(state: AndroidObservedState) -> &'static str {
    match state {
        AndroidObservedState::Enabled => "未挂起",
        AndroidObservedState::Suspended => "已挂起",
        AndroidObservedState::Disabled => "已停用",
        AndroidObservedState::Unknown => "未知",
    }
}

fn component_eligibility_label(component: &AndroidCleanupComponent) -> String {
    if let Some(reason) = component.protected_reason.as_deref() {
        format!("仅只读：{reason}")
    } else if component.suspension_supported {
        "策略允许进入预览；仍需状态复核和明确确认".to_owned()
    } else {
        "挂起行为未验证；仅只读".to_owned()
    }
}

fn is_xiaomi_msa_alias(package_name: &str) -> bool {
    matches!(
        package_name,
        "com.miui.systemAdSolution" | "com.miui.msa.global"
    )
}

fn quick_app_suspension_label(state: AndroidObservedState) -> &'static str {
    match state {
        AndroidObservedState::Enabled => "未挂起",
        AndroidObservedState::Suspended => "已挂起",
        AndroidObservedState::Disabled => "已停用",
        AndroidObservedState::Unknown => "未知",
    }
}

fn quick_app_running_label(running: Option<bool>) -> &'static str {
    match running {
        Some(true) => "运行中",
        Some(false) => "未运行",
        None => "未知",
    }
}

fn run_cleanup(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    let action = action.to_ascii_lowercase();
    match action.as_str() {
        "suspend" => {
            let options = parse_options(&args[1..], &["--serial", "--packages", "--confirm"])?;
            let serial = required_option(&options, "--serial")?;
            let package_names = required_option(&options, "--packages")?
                .split(',')
                .map(str::trim)
                .filter(|package| !package.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let cancellation = cancellation_token();
            let session = device_session_with_token(serial, cancellation.clone())?;
            let scanner = AndroidCleanupScanner;
            let plan = scanner
                .plan_suspend(&session, &package_names, &cancellation)
                .map_err(|error| map_device_error(error, serial, "生成组件挂起预览失败"))?;
            print_cleanup_preview(&plan);
            if !plan.changes.is_empty()
                && !confirm_after_preview(&options, ANDROID_CLEANUP_CONFIRMATION)?
            {
                return Ok(());
            }
            apply_cleanup_plan(scanner, session, plan, serial, cancellation)
        }
        "restore" => {
            let options = parse_options(
                &args[1..],
                &["--serial", "--backup", "--legacy-file", "--confirm"],
            )?;
            let serial = required_option(&options, "--serial")?;
            let restore_source = parse_cleanup_restore_source(&options)?;
            let cancellation = cancellation_token();
            let legacy_source = match restore_source {
                CleanupRestoreSource::LegacyFile(path) => Some(
                    WindowsAndroidBackupStore
                        .read_legacy_suspended_backup(Path::new(path), &cancellation)
                        .map_err(|error| (1, error.to_string()))?,
                ),
                CleanupRestoreSource::RustBackup(_) => None,
            };
            let session = device_session_with_token(serial, cancellation.clone())?;
            let scanner = AndroidCleanupScanner;
            let backups = AndroidBackupProvider::new();
            let plan = match (restore_source, legacy_source.as_ref()) {
                (CleanupRestoreSource::LegacyFile(_), Some(source)) => {
                    scanner.plan_restore_legacy(&session, source, &cancellation)
                }
                (CleanupRestoreSource::RustBackup(backup_id), None) => {
                    scanner.plan_restore(&session, backup_id, &backups, &cancellation)
                }
                _ => return Err((1, "组件恢复来源校验状态异常；未修改设备。".to_owned())),
            }
            .map_err(|error| map_device_error(error, serial, "生成组件恢复预览失败"))?;
            print_cleanup_preview(&plan);
            if !plan.changes.is_empty()
                && !confirm_after_preview(
                    &options,
                    if plan.unbound_legacy_source {
                        ANDROID_LEGACY_CLEANUP_CONFIRMATION
                    } else {
                        ANDROID_CLEANUP_CONFIRMATION
                    },
                )?
            {
                return Ok(());
            }
            apply_cleanup_plan(scanner, session, plan, serial, cancellation)
        }
        _ => Err((2, usage())),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CleanupRestoreSource<'a> {
    RustBackup(&'a str),
    LegacyFile(&'a str),
}

fn parse_cleanup_restore_source(
    options: &HashMap<String, String>,
) -> Result<CleanupRestoreSource<'_>, (u8, String)> {
    match (
        options.get("--backup").map(String::as_str),
        options.get("--legacy-file").map(String::as_str),
    ) {
        (Some(backup_id), None) => Ok(CleanupRestoreSource::RustBackup(backup_id)),
        (None, Some(path)) => Ok(CleanupRestoreSource::LegacyFile(path)),
        _ => Err((
            2,
            "必须且只能提供 --backup <ID> 或 --legacy-file <PATH> 其中一个。".to_owned(),
        )),
    }
}

fn apply_cleanup_plan(
    scanner: AndroidCleanupScanner,
    session: AndroidDeviceSession,
    plan: AndroidCleanupPlan,
    serial: &str,
    cancellation: CancellationToken,
) -> Result<(), (u8, String)> {
    if plan.changes.is_empty() {
        println!("预览没有需要应用的组件变更；设备未修改。备份来源如有匹配项仍保持原样。 ");
        return Ok(());
    }
    let result = scanner
        .apply_plan(
            &session,
            plan,
            true,
            &AndroidBackupProvider::new(),
            &cancellation,
            |completed, total| println!("Android 组件变更进度：{completed}/{total}"),
        )
        .map_err(|error| map_device_error(error, serial, "Android 组件变更失败"))?;
    println!(
        "组件变更结束：完成 {} 项，失败 {} 项；恢复备份已创建。",
        result.completed.len(),
        result.failed.len()
    );
    for warning in &result.warnings {
        println!("提示：{warning}");
    }
    if result.cancelled {
        println!("操作已取消；已完成的项目可从备份中恢复。");
    }
    if result.failed.is_empty() && !result.cancelled {
        Ok(())
    } else {
        Err((
            1,
            "部分 Android 组件变更未完成；请检查恢复备份。".to_owned(),
        ))
    }
}

fn print_cleanup_preview(plan: &AndroidCleanupPlan) {
    println!(
        "预览：将变更 {} 项，跳过 {} 项。",
        plan.changes.len(),
        plan.skipped.len()
    );
    for warning in &plan.warnings {
        println!("提示：{warning}");
    }
    for change in &plan.changes {
        println!(
            "{}：{} → {}",
            change.display_name,
            change.expected_state.label(),
            if change.desired_suspended {
                "挂起"
            } else {
                "恢复"
            }
        );
        if let Some(network_access) = &change.network_access {
            println!(
                "  MSA 联网策略：{} → {}",
                if network_access.expected_enabled {
                    "允许"
                } else {
                    "限制"
                },
                if network_access.desired_enabled {
                    "允许"
                } else {
                    "限制"
                }
            );
        }
    }
}

fn print_quick_app_result(result: &app_core::android_quickapps::AndroidQuickAppServiceResult) {
    println!(
        "快应用服务已{}。备份已{}。",
        if result.service_enabled {
            "开启"
        } else {
            "关闭"
        },
        if result.backup_id.is_some() {
            "创建并保留"
        } else {
            "无需创建"
        }
    );
    match result.force_stopped {
        Some(true) => println!("com.vivo.hybrid 已确认结束。"),
        Some(false) => {
            println!("服务开关已复核，但无法确认结束 com.vivo.hybrid；可手动关闭该应用。")
        }
        None => {}
    }
}

fn quick_app_exit_status(
    result: &app_core::android_quickapps::AndroidQuickAppServiceResult,
) -> Result<(), (u8, String)> {
    if result.force_stopped == Some(false) {
        Err((
            1,
            "快应用服务开关已复核，但无法确认结束固定进程；属于部分完成。".to_owned(),
        ))
    } else {
        Ok(())
    }
}

fn device_session(serial: &str) -> Result<AndroidDeviceSession, (u8, String)> {
    device_session_with_token(serial, cancellation_token())
}

fn device_session_with_token(
    serial: &str,
    cancellation: CancellationToken,
) -> Result<AndroidDeviceSession, (u8, String)> {
    let adb = adb_provider();
    AndroidDeviceSession::new(adb, serial.to_owned(), cancellation)
        .map_err(|error| map_device_error(error, serial, "建立 Android 设备会话失败"))
}

fn adb_provider() -> AndroidAdbProvider {
    AndroidAdbProvider::new(android_app_root(), None)
}

fn android_app_root() -> PathBuf {
    let executable_parent = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    executable_parent
        .as_deref()
        .and_then(|parent| {
            parent
                .ancestors()
                .find(|path| path.join("runtimes").is_dir())
        })
        .map(Path::to_path_buf)
        .or(executable_parent)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

fn parse_options(
    args: &[String],
    allowed: &[&str],
) -> Result<HashMap<String, String>, (u8, String)> {
    let mut options = HashMap::new();
    let mut index = 0;
    while index < args.len() {
        let name = &args[index];
        if !allowed
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
        {
            return Err((2, format!("含有不支持的参数。\n{}", usage())));
        }
        if options.contains_key(&name.to_ascii_lowercase()) {
            return Err((2, format!("参数 {name} 不能重复。")));
        }
        if name.eq_ignore_ascii_case("--confirm") {
            options.insert(name.to_ascii_lowercase(), String::new());
            index += 1;
            continue;
        }
        let Some(value) = args.get(index + 1).filter(|value| !value.starts_with("--")) else {
            return Err((2, format!("参数 {name} 缺少值。")));
        };
        if value.trim().is_empty() {
            return Err((2, format!("参数 {name} 不能为空。")));
        }
        options.insert(name.to_ascii_lowercase(), value.clone());
        index += 2;
    }
    Ok(options)
}

fn required_option<'a>(
    options: &'a HashMap<String, String>,
    name: &str,
) -> Result<&'a str, (u8, String)> {
    options
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| (2, format!("缺少必需参数 {name}。")))
}

fn confirm_after_preview(
    options: &HashMap<String, String>,
    expected: &str,
) -> Result<bool, (u8, String)> {
    if !options.contains_key("--confirm") {
        println!("未提供 --confirm；仅显示预览，设备未修改。");
        return Ok(false);
    }
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        println!("标准输入不是交互终端；仅显示预览，设备未修改。");
        return Err((
            2,
            "提供了 --confirm，但标准输入不是交互终端；未执行设备变更。".to_owned(),
        ));
    }
    println!("精确确认短语：{expected}");
    print!("请完整输入该短语以执行变更：");
    let _ = io::stdout().flush();
    let mut input = String::new();
    match stdin.read_line(&mut input) {
        Ok(_)
            if input.trim_end_matches(|character| character == '\r' || character == '\n')
                == expected =>
        {
            Ok(true)
        }
        _ => {
            println!("确认短语不匹配或无法读取；仅显示预览，设备未修改。");
            Err((2, "确认短语不匹配或无法读取；未执行设备变更。".to_owned()))
        }
    }
}

fn enabled_label(enabled: bool) -> &'static str {
    if enabled {
        "开启"
    } else {
        "关闭"
    }
}

fn map_device_error(error: impl std::fmt::Display, serial: &str, prefix: &str) -> (u8, String) {
    let message = error.to_string().replace(serial, "<已隐藏设备标识>");
    if message
        .to_ascii_lowercase()
        .contains(&serial.to_ascii_lowercase())
    {
        (
            1,
            format!("{prefix}：设备操作失败；错误详情已省略以保护设备标识。"),
        )
    } else {
        (1, format!("{prefix}：{message}"))
    }
}

fn usage() -> String {
    let mut text = usage_without_finalize();
    text = text.replace(
        "  antidefender-cli android quickapp restore --serial <SERIAL> --backup <ID> [--confirm]",
        "  antidefender-cli android quickapp restore --serial <SERIAL> (--backup <ID> | --legacy-file <PATH>) [--confirm]",
    );
    text = text.replace(
        "  antidefender-cli android cleanup restore --serial <SERIAL> --backup <ID> [--confirm]",
        "  antidefender-cli android cleanup restore --serial <SERIAL> (--backup <ID> | --legacy-file <PATH>) [--confirm]",
    );
    if let Some(exit_codes_start) = text.find("\n退出码：") {
        text.insert_str(
            exit_codes_start,
            "\n旧版快应用恢复仅读取当前用户旧版备份目录中用户指定的 quickapp-setting.json，要求固定 key、0/1 原值和设备序列号匹配；确认后先创建 Rust 执行前备份，复读验证，并保留旧文件。",
        );
    }
    let ui_check_line = "  antidefender-cli android ui-check --serial <SERIAL>";
    if let Some(ui_check_start) = text.find(ui_check_line) {
        let ui_check_end = ui_check_start + ui_check_line.len();
        text.insert_str(
            ui_check_end,
            "\n  antidefender-cli android ui-list --serial <SERIAL> [--show-content] [--include-systemui]\n  antidefender-cli android ui-scan --serial <SERIAL> [--max-pages <1..60>] [--show-content]",
        );
    }
    let quickapp_check_line = "  antidefender-cli android quickapp check --serial <SERIAL>";
    if let Some(quickapp_check_start) = text.find(quickapp_check_line) {
        let quickapp_check_end = quickapp_check_start + quickapp_check_line.len();
        text.insert_str(
            quickapp_check_end,
            "\n  antidefender-cli android quickapp --serial <SERIAL>  # 上游默认只读检查语义\n  antidefender-cli android quickapp usage --serial <SERIAL>  # 显式读取固定清单使用事件",
        );
    }
    let status_json_line = "  antidefender-cli android status-json --serial <SERIAL>";
    if let Some(status_json_start) = text.find(status_json_line) {
        let status_json_end = status_json_start + status_json_line.len();
        text.insert_str(
            status_json_end,
            "\n  antidefender-cli android recipe-coverage [--recipe <RECIPE_ID>]\n  antidefender-cli android upstream-version-check",
        );
    }
    let check_line = "  antidefender-cli android check --serial <SERIAL>";
    if let Some(check_start) = text.find(check_line) {
        let check_end = check_start + check_line.len();
        text.insert_str(
            check_end,
            "\n  antidefender-cli android window-observe --serial <SERIAL> [--show-owner]\n  antidefender-cli android page-check --serial <SERIAL> --package <PACKAGE> --component <COMPONENT> --title <TITLE>",
        );
    }
    let backup_list_line = "  antidefender-cli android backup list";
    if let Some(backup_list_start) = text.find(backup_list_line) {
        let backup_list_end = backup_list_start + backup_list_line.len();
        text.insert_str(
            backup_list_end,
            "\n  antidefender-cli android backup legacy-discover  # 只读盘点旧版备份，不导入或恢复\n  antidefender-cli android backup create --serial <SERIAL> [--confirm]\n  antidefender-cli android backup inspect --id <BACKUP_ID> [--serial <SERIAL>]\n  antidefender-cli android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>\n  antidefender-cli android backup delete --id <BACKUP_ID> [--confirm]\n  antidefender-cli android backup restore components --serial <SERIAL> --backup <ID> [--apply]\n  antidefender-cli android backup restore quickapp --serial <SERIAL> --backup <ID> [--apply]\n  antidefender-cli android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]\n本机备份 export 会创建新 JSON 文件，不修改手机且拒绝覆盖；delete 不带 --confirm 仅预览，带 --confirm 必须通过交互终端精确确认。",
        );
    }
    let explore_line = "  antidefender-cli android explore --serial <SERIAL> [--output <JSON>]";
    if let Some(explore_start) = text.find(explore_line) {
        let explore_end = explore_start + explore_line.len();
        text.insert_str(
            explore_end,
            "\n  antidefender-cli android adapt explore --serial <SERIAL> [--package <PACKAGE> ...] [--output <TSV>]\n  antidefender-cli android adapt tsv-summary --input <TSV> [--pick <TXT> ...]  # 本机离线计数与摘要，不连接手机\n  antidefender-cli android adapt gen --report <JSON> --selections <JSON>\n  antidefender-cli android adapt gen --report <JSON> --input <TSV> --bindings <JSON> [--pick <TXT> ...]\n  antidefender-cli android adapt check --id <DRAFT_ID>  # 本机离线自检，不连接手机\n  antidefender-cli android adapt draft check --id <DRAFT_ID>",
        );
    }
    let insert_at = text.find("\n写操作").unwrap_or(text.len());
    text.insert_str(
        insert_at,
        "\nadapt tsv-summary 只读取最多 1 MiB 的 TSV 与最多 8 个、总计不超过 1 MiB 且含有效标题不超过 20,000 条的 --pick 清单并输出计数及 TSV SHA-256；不连接设备、保存输入或生成草稿。adapt gen TSV 模式要求 bindings JSON 声明 schemaVersion、当前 report 的 snapshotId、tsvSha256 和逐行 selection；每项必须设置 sourceBindingConfirmed=true 表示用户已人工核对 package/page/title 与 targetId 的对应关系。逐行 lineNumber 必须唯一，targetText 必须与来源行标题精确一致，目标 ID 与 TSV 当前开关状态必须匹配探路报告。未匹配标题、语义不明的已选项或不一致的绑定会拒绝生成；保护项按上游规则跳过。所有草稿仍不可执行，不生成或运行 Python。adapt check 仅离线检查本地草稿，不连接手机或验证设备兼容性。\n  antidefender-cli android finalize finish --serial <SERIAL> --backup <ID> [--confirm]\n  antidefender-cli android finalize dev-off --serial <SERIAL> [--confirm]",
    );
    text
}

fn usage_without_finalize() -> String {
    "用法：\n  antidefender-cli android devices [--serial <SERIAL>]\n  antidefender-cli android platform-tools install [--confirm]\n  antidefender-cli android components --serial <SERIAL>\n  antidefender-cli android usb scan\n  antidefender-cli android channels --serial <SERIAL>\n  antidefender-cli android channels export --serial <SERIAL> --output <ABSOLUTE_PATH> [--format json|tsv]\n  antidefender-cli android channels preview --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>...\n  antidefender-cli android channels disable --serial <SERIAL> (--channel <PACKAGE:CHANNEL_ID>... | --file <TSV>) [--apply]\n  antidefender-cli android channels enable --serial <SERIAL> (--channel <PACKAGE:CHANNEL_ID>... | --file <TSV>) [--apply]\n  antidefender-cli android channels restore --serial <SERIAL> --backup <ID> [--apply]\n  antidefender-cli android channels verify --serial <SERIAL> (--channel <PACKAGE:CHANNEL_ID>... | --file <TSV>)\n  antidefender-cli android check --serial <SERIAL>\n  antidefender-cli android ui-check --serial <SERIAL>\n  antidefender-cli android status-json --serial <SERIAL>\n  antidefender-cli android explore --serial <SERIAL> [--output <JSON>]\n  antidefender-cli android adapt draft save --report <JSON> --selections <JSON>\n  antidefender-cli android adapt draft list\n  antidefender-cli android adapt draft show --id <DRAFT_ID>\n  antidefender-cli android backup list\n  antidefender-cli android quickapp check --serial <SERIAL>\n  antidefender-cli android quickapp list --serial <SERIAL>  # 同义只读检查\n  antidefender-cli android quickapp status --serial <SERIAL>\n  antidefender-cli android quickapp disable --serial <SERIAL> [--confirm]\n  antidefender-cli android quickapp restore --serial <SERIAL> --backup <ID> [--confirm]\n  antidefender-cli android cleanup suspend --serial <SERIAL> --packages <包名,...> [--confirm]\n  antidefender-cli android cleanup restore --serial <SERIAL> --backup <ID> [--confirm]\n通常写操作默认仅预览；需要 --confirm 的命令在提供该参数后，必须使用交互终端输入完整确认短语。Platform-Tools 安装会下载固定官方 ZIP，完成 SHA-256 与文件校验，并拒绝覆盖已存在版本；不带 --confirm 仅显示计划。通知渠道批量启用、关闭和恢复仅在显式提供 --apply 后进入精确短语确认；每批最多 512 个目标，先创建覆盖目标的执行前备份，逐项复核，失败或结果未知时停止并以非零码报告部分完成。启用仅接受用户显式清单中的营销候选，且要求当前状态明确为关闭、应用通知总开关开启并且未命中保护/系统锁定规则。渠道导出默认 JSON（最多 4 MiB）；可显式选择 TSV（三列包名、渠道 ID、渠道名，最多 1 MiB）。TSV 省略应用显示名；当候选超过 512 项时需编辑或拆分后再作为操作批次使用。渠道清单文件只接受不超过 1 MiB 的 UTF-8 TSV（可带 BOM），最多 512 个唯一目标；文件必须在建立设备会话前完整校验。参数错误或确认输入错误以退出码 2 结束。\n退出码：0 = 命令或只读预览完成；1 = 设备或操作失败、结果无法确认；2 = 参数错误、未知操作或确认输入错误；130 = 收到 Ctrl+C/Ctrl+Break，结果可能部分完成。"
        .to_owned()
}

#[cfg(test)]
mod adaptation_tsv_cli_option_tests {
    use super::{
        append_adaptation_pick_titles, parse_adaptation_tsv_draft_options,
        parse_adaptation_tsv_summary_options,
    };
    use app_core::android_adaptation::ANDROID_ADAPTATION_PICK_MAX_ROWS;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn accepts_one_tsv_and_repeated_pick_lists() {
        assert_eq!(
            parse_adaptation_tsv_summary_options(&args(&[
                "--input",
                "explore.tsv",
                "--pick",
                "picked-a.txt",
                "--pick",
                "picked-b.txt",
            ]))
            .unwrap(),
            (
                "explore.tsv".to_owned(),
                vec!["picked-a.txt".to_owned(), "picked-b.txt".to_owned()]
            )
        );
    }

    #[test]
    fn rejects_duplicate_input_missing_values_and_unknown_options() {
        assert!(parse_adaptation_tsv_summary_options(&args(&[
            "--input",
            "first.tsv",
            "--input",
            "second.tsv",
        ]))
        .unwrap_err()
        .1
        .contains("不能重复"));
        assert!(parse_adaptation_tsv_summary_options(&args(&["--input"]))
            .unwrap_err()
            .1
            .contains("缺少文件路径"));
        assert!(
            parse_adaptation_tsv_summary_options(&args(&["--unknown", "file"]))
                .unwrap_err()
                .1
                .contains("不支持")
        );
    }

    #[test]
    fn rejects_more_than_eight_pick_files() {
        let mut values = vec!["--input".to_owned(), "explore.tsv".to_owned()];
        for index in 0..=8 {
            values.push("--pick".to_owned());
            values.push(format!("picked-{index}.txt"));
        }
        let error = parse_adaptation_tsv_summary_options(&values).unwrap_err();
        assert!(error.1.contains("最多可以指定 8 个"));
    }

    #[test]
    fn accepts_tsv_draft_binding_options_and_repeated_picks() {
        assert_eq!(
            parse_adaptation_tsv_draft_options(&args(&[
                "--report",
                "report.json",
                "--input",
                "explore.tsv",
                "--bindings",
                "bindings.json",
                "--pick",
                "picked-a.txt",
                "--pick",
                "picked-b.txt",
            ]))
            .unwrap(),
            (
                "report.json".to_owned(),
                "explore.tsv".to_owned(),
                "bindings.json".to_owned(),
                vec!["picked-a.txt".to_owned(), "picked-b.txt".to_owned()],
            )
        );
    }

    #[test]
    fn rejects_incomplete_duplicate_or_unknown_tsv_draft_options() {
        assert!(parse_adaptation_tsv_draft_options(&args(&[
            "--report",
            "report.json",
            "--input",
            "explore.tsv",
        ]))
        .unwrap_err()
        .1
        .contains("--bindings"));
        assert!(parse_adaptation_tsv_draft_options(&args(&[
            "--report",
            "report.json",
            "--report",
            "other.json",
            "--input",
            "explore.tsv",
            "--bindings",
            "bindings.json",
        ]))
        .unwrap_err()
        .1
        .contains("不能重复"));
        assert!(parse_adaptation_tsv_draft_options(&args(&[
            "--report",
            "report.json",
            "--input",
            "explore.tsv",
            "--bindings",
            "bindings.json",
            "--unknown",
            "value",
        ]))
        .unwrap_err()
        .1
        .contains("不支持"));
    }

    #[test]
    fn pick_title_row_limit_is_aggregate_across_files() {
        let mut current = vec![String::new(); ANDROID_ADAPTATION_PICK_MAX_ROWS];
        let error = append_adaptation_pick_titles(&mut current, vec!["x".to_owned()]).unwrap_err();
        assert!(error.1.contains("20,000"));
        assert_eq!(current.len(), ANDROID_ADAPTATION_PICK_MAX_ROWS);
    }
}

#[cfg(test)]
mod quick_app_restore_source_tests {
    use super::{parse_options, parse_quick_app_restore_source, QuickAppRestoreSource};

    fn parsed(values: &[&str]) -> Result<&'static str, (u8, String)> {
        let args = values
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>();
        let options = parse_options(&args, &["--backup", "--legacy-file"])?;
        Ok(match parse_quick_app_restore_source(&options)? {
            QuickAppRestoreSource::RustBackup(_) => "rust",
            QuickAppRestoreSource::LegacyFile(_) => "legacy",
        })
    }

    #[test]
    fn requires_exactly_one_restore_source() {
        assert_eq!(parsed(&["--backup", "backup-1"]).unwrap(), "rust");
        assert_eq!(
            parsed(&["--legacy-file", "C:\\backup\\quickapp-setting.json"]).unwrap(),
            "legacy"
        );
        assert!(parsed(&[]).unwrap_err().1.contains("必须且只能"));
        assert!(
            parsed(&["--backup", "backup-1", "--legacy-file", "old.json"])
                .unwrap_err()
                .1
                .contains("必须且只能")
        );
    }
}

#[cfg(test)]
mod cleanup_restore_source_tests {
    use super::{parse_cleanup_restore_source, parse_options, CleanupRestoreSource};

    fn parsed(values: &[&str]) -> Result<&'static str, (u8, String)> {
        let args = values
            .iter()
            .map(|value| (*value).to_owned())
            .collect::<Vec<_>>();
        let options = parse_options(&args, &["--backup", "--legacy-file"])?;
        Ok(match parse_cleanup_restore_source(&options)? {
            CleanupRestoreSource::RustBackup(_) => "rust",
            CleanupRestoreSource::LegacyFile(_) => "legacy",
        })
    }

    #[test]
    fn requires_exactly_one_cleanup_restore_source() {
        assert_eq!(parsed(&["--backup", "backup-1"]).unwrap(), "rust");
        assert_eq!(
            parsed(&["--legacy-file", "C:\\Users\\me\\suspended.txt"]).unwrap(),
            "legacy"
        );
        assert!(parsed(&[]).unwrap_err().1.contains("必须且只能"));
        assert!(
            parsed(&["--backup", "backup-1", "--legacy-file", "old.txt"])
                .unwrap_err()
                .1
                .contains("必须且只能")
        );
    }
}

#[cfg(test)]
mod ui_list_option_tests {
    use super::{parse_ui_list_options, AndroidUiListOptions};

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn ui_list_defaults_to_hidden_page_content() {
        assert_eq!(
            parse_ui_list_options(&args(&["--serial", "device-1"])).unwrap(),
            AndroidUiListOptions {
                serial: "device-1".to_owned(),
                show_content: false,
                include_system_ui: false,
            }
        );
    }

    #[test]
    fn ui_list_requires_content_flag_before_system_ui_flag() {
        let error = parse_ui_list_options(&args(&["--serial", "device-1", "--include-systemui"]))
            .unwrap_err();
        assert!(error.contains("--show-content"));
    }

    #[test]
    fn ui_list_rejects_duplicate_and_unknown_options() {
        assert!(
            parse_ui_list_options(&args(&["--serial", "device-1", "--serial", "device-2",]))
                .unwrap_err()
                .contains("不能重复")
        );
        assert!(
            parse_ui_list_options(&args(&["--serial", "device-1", "--tap"]))
                .unwrap_err()
                .contains("不支持")
        );
    }
}

#[cfg(test)]
mod ui_scan_option_tests {
    use super::{parse_ui_scan_options, AndroidUiScanOptions};

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn ui_scan_defaults_to_hidden_content_and_sixty_page_limit() {
        assert_eq!(
            parse_ui_scan_options(&args(&["--serial", "device-1"])).unwrap(),
            AndroidUiScanOptions {
                serial: "device-1".to_owned(),
                show_content: false,
                max_pages: 60,
            }
        );
    }

    #[test]
    fn ui_scan_accepts_explicit_content_and_bounded_page_limit() {
        assert_eq!(
            parse_ui_scan_options(&args(&[
                "--show-content",
                "--max-pages",
                "12",
                "--serial",
                "device-1",
            ]))
            .unwrap(),
            AndroidUiScanOptions {
                serial: "device-1".to_owned(),
                show_content: true,
                max_pages: 12,
            }
        );
    }

    #[test]
    fn ui_scan_rejects_page_limits_outside_one_to_sixty() {
        for value in ["0", "61", "many"] {
            let error =
                parse_ui_scan_options(&args(&["--serial", "device-1", "--max-pages", value]))
                    .unwrap_err();
            assert!(error.contains("1 到 60"));
        }
    }

    #[test]
    fn ui_scan_rejects_duplicate_and_unknown_options() {
        assert!(parse_ui_scan_options(&args(&[
            "--serial",
            "device-1",
            "--max-pages",
            "5",
            "--max-pages",
            "6",
        ]))
        .unwrap_err()
        .contains("不能重复"));
        assert!(
            parse_ui_scan_options(&args(&["--serial", "device-1", "--tap"]))
                .unwrap_err()
                .contains("不支持")
        );
    }
}

#[cfg(test)]
mod device_connection_guidance_tests {
    use super::device_connection_guidance;
    use app_core::android_device::AndroidConnectionState;

    #[test]
    fn gives_recovery_guidance_only_for_unauthorized_and_offline_devices() {
        assert_eq!(
            device_connection_guidance(AndroidConnectionState::Unauthorized),
            Some("请在手机上点“允许 USB 调试”")
        );
        assert_eq!(
            device_connection_guidance(AndroidConnectionState::Offline),
            Some("请重插数据线或重开无线调试")
        );
        assert_eq!(
            device_connection_guidance(AndroidConnectionState::Device),
            None
        );
        assert_eq!(
            device_connection_guidance(AndroidConnectionState::Missing),
            None
        );
        assert_eq!(
            device_connection_guidance(AndroidConnectionState::Unknown),
            None
        );
    }
}
