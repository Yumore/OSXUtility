use app_core::cleanup_audit::{CleanupAuditProvider, CleanupCandidate};
use app_core::cleanup_operation::CleanupExecutor;
use app_core::component_store_cleanup::{
    component_store_cleanup_authorized, run_component_store_cleanup, ComponentStoreCleanupProvider,
};
use app_core::just_clean_c_drive::{
    build_just_clean_c_drive_steps, JustCleanCDriveAction, JustCleanCDriveAuditDomain,
    JustCleanCDriveConfirmation, JustCleanCDriveOperationMode, JustCleanCDriveOptions,
    JustCleanCDriveRunSummary, JustCleanCDriveStep,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use app_core::system_audit::SystemMetricsProvider;
use app_core::system_cleanup::{
    run_system_cleanup_action, system_cleanup_authorized, SystemCleanupAction,
    SystemCleanupProvider, SystemCleanupSnapshot,
};
use app_integration::{WindowsComponentStoreCleanup, WindowsSystemCleanup};
use app_platform_windows::{
    WindowsCleanupExecutor, WindowsJustCleanStage1Audit, WindowsJustCleanStage1ExtrasAudit,
    WindowsJustCleanStage2UpdateCacheAudit, WindowsJustCleanStage3Audit,
    WindowsJustCleanStage4Audit, WindowsPlatform, WindowsSystemMetrics,
};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const COMMAND_NAMES: [&str; 2] = ["just-clean-c-drive", "--just-clean-c-drive"];

pub fn extract_args(args: &[String]) -> Option<Vec<String>> {
    if args.first().is_some_and(|first| {
        COMMAND_NAMES
            .iter()
            .any(|name| first.eq_ignore_ascii_case(name))
    }) {
        return Some(args[1..].to_vec());
    }
    if args.len() >= 2
        && args[0].eq_ignore_ascii_case("--cli")
        && args[1].eq_ignore_ascii_case("just-clean-c-drive")
    {
        return Some(args[2..].to_vec());
    }
    None
}

pub fn run(args: &[String]) -> Result<(), (u8, String)> {
    let options = JustCleanCDriveOptions::parse(args).map_err(|error| (2, error))?;
    #[cfg(not(windows))]
    {
        let _ = options;
        return Err((2, "just-clean-c-drive 目前仅支持 Windows。".to_owned()));
    }
    #[cfg(windows)]
    run_windows(options)
}

#[cfg(windows)]
fn run_windows(options: JustCleanCDriveOptions) -> Result<(), (u8, String)> {
    let mut log = RunLog::new();
    log.write(&format!("C 盘清理模式：{}。", options.mode_label()));
    if let Some(path) = log.path() {
        log.write(&format!("日志：{}", path.display()));
    } else {
        log.write("临时日志不可用；本次记录仅输出到终端。 ");
    }

    let metrics = WindowsSystemMetrics
        .collect()
        .map_err(|error| (1, error.to_string()))?;
    let drive = &metrics.system_drive;
    let available_bytes_before = drive.available_bytes;
    let used_bytes = drive.total_bytes.saturating_sub(drive.available_bytes);
    let use_percent = if drive.total_bytes == 0 {
        0.0
    } else {
        used_bytes as f64 * 100.0 / drive.total_bytes as f64
    };
    log.write(&format!(
        "系统盘 {}：总容量 {} 字节，已用 {} 字节（{use_percent:.1}%），剩余 {} 字节。",
        drive.root, drive.total_bytes, used_bytes, drive.available_bytes
    ));

    if options.operation_mode() == JustCleanCDriveOperationMode::Execute {
        let platform = WindowsPlatform
            .snapshot()
            .map_err(|error| (1, error.to_string()))?;
        if !platform.elevated {
            return Err((
                2,
                "执行清理需要管理员权限；请使用管理员身份重新启动 AntiDefender。".to_owned(),
            ));
        }
    }

    if !ask(&options, "确认开始清理", &mut log).map_err(|error| (1, error))? {
        log.write("用户取消，退出。 ");
        return Ok(());
    }

    let mut summary = JustCleanCDriveRunSummary {
        preview: options.dry_run,
        phase_count: 0,
        ..JustCleanCDriveRunSummary::default()
    };
    let mut pending_orphans = None::<Vec<CleanupCandidate>>;
    let steps = build_just_clean_c_drive_steps(options);
    let metrics_root = drive.root.clone();
    let system_cleanup = WindowsSystemCleanup;
    let component_store = WindowsComponentStoreCleanup;

    for phase in options.phases() {
        if !ask(&options, phase.prompt(), &mut log).map_err(|error| (1, error))? {
            summary.skipped_phase_count += 1;
            log.write(&format!("阶段 {} 已跳过。", phase.number()));
            continue;
        }
        summary.phase_count += 1;
        log.write(&format!("开始阶段 {}：{}。", phase.number(), phase.label()));
        for step in steps.iter().filter(|step| step.phase == phase) {
            let step_result = (|| -> Result<(), (u8, String)> {
                match step.action {
                    JustCleanCDriveAction::CleanupFiles(domain) => {
                        if domain == JustCleanCDriveAuditDomain::EspIdfOldToolchains {
                            run_esp_idf_old_toolchains(
                                domain,
                                &metrics_root,
                                &options,
                                &mut summary,
                                &mut log,
                            )?;
                            return Ok(());
                        }
                        if !confirm_step(step, &options, None, &mut log)? {
                            return Ok(());
                        }
                        run_cleanup_domain(
                            domain,
                            &metrics_root,
                            &options,
                            &mut summary,
                            &mut log,
                        )?;
                    }
                    JustCleanCDriveAction::ScanFiles(domain) => {
                        if !confirm_step(step, &options, None, &mut log)? {
                            pending_orphans = Some(Vec::new());
                            return Ok(());
                        }
                        let candidates =
                            scan_domain(domain, &metrics_root, &mut summary, &mut log)?;
                        for candidate in &candidates {
                            log.write(&format!(
                                "孤儿 node_modules 候选：{}；{} 字节。",
                                candidate.path, candidate.byte_count
                            ));
                        }
                        pending_orphans = Some(candidates);
                    }
                    JustCleanCDriveAction::QuarantineScannedFiles(domain) => {
                        let candidates = pending_orphans.take().unwrap_or_default();
                        if candidates.is_empty() {
                            log.write("未发现孤儿 node_modules；无需删除。");
                            return Ok(());
                        }
                        let prompt = format!("删除以上 {} 个孤儿 node_modules？", candidates.len());
                        if !ask(&options, &prompt, &mut log).map_err(|error| (1, error))? {
                            log.write("已保留孤儿 node_modules 候选。");
                            return Ok(());
                        }
                        if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
                            for candidate in &candidates {
                                log.write(&format!(
                                    "[预览] 将清理 {}；估算 {} 字节。",
                                    candidate.path, candidate.byte_count
                                ));
                            }
                        } else {
                            quarantine_candidates(&candidates, domain, &mut summary, &mut log)?;
                        }
                    }
                    JustCleanCDriveAction::EmptyRecycleBin => {
                        if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
                            log.write("[预览] 将清空 Windows 回收站。 ");
                        } else {
                            let result = WindowsCleanupExecutor
                                .quarantine(&[], &OperationId::new().to_string(), true)
                                .map_err(|error| (2, error.to_string()))?;
                            if result.recycle_bin_status.starts_with("Failed:") {
                                summary.failed_count += 1;
                                log.write(&format!(
                                    "回收站清空失败：{}。",
                                    result.recycle_bin_status
                                ));
                            } else {
                                summary.succeeded_count += 1;
                                log.write(&format!("回收站：{}。", result.recycle_bin_status));
                            }
                        }
                    }
                    JustCleanCDriveAction::RunCleanMgr => {
                        run_system_step(
                            SystemCleanupAction::RunCleanMgr,
                            options,
                            &system_cleanup,
                            None,
                            &mut summary,
                            &mut log,
                        )?;
                    }
                    JustCleanCDriveAction::RunComponentStoreCleanup => {
                        if !confirm_step(step, &options, None, &mut log)? {
                            return Ok(());
                        }
                        if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
                            let analysis = component_store
                                .analyze()
                                .map_err(|error| (1, error.to_string()))?;
                            log_command_result("DISM 组件存储分析", &analysis, &mut log);
                            log.write("[预览] 未启动 DISM 组件存储清理。");
                            if !analysis.succeeded() {
                                summary.failed_count += 1;
                            }
                        } else {
                            let result = run_component_store_cleanup(&component_store)
                                .map_err(|error| (1, error.to_string()))?;
                            log.write(&format!("DISM：{}", result.summary));
                            log_command_result("DISM 分析", &result.analysis, &mut log);
                            log_command_result("DISM 清理", &result.cleanup, &mut log);
                            if result.status
                            == app_core::component_store_cleanup::ComponentStoreCleanupStatus::Success
                            && component_store_cleanup_authorized(
                                Some(&result.analysis),
                                true,
                                "CLEAN-DISM-COMPONENTS",
                            )
                        {
                            summary.succeeded_count += 1;
                        } else {
                            summary.failed_count += 1;
                        }
                        }
                    }
                    JustCleanCDriveAction::DeleteOldestShadowCopy
                    | JustCleanCDriveAction::DisableHibernation
                    | JustCleanCDriveAction::DeleteWindowsOld => {
                        let action = step
                            .action
                            .system_cleanup_action()
                            .ok_or_else(|| (2, "系统清理 action 映射缺失。".to_owned()))?;
                        run_system_step(
                            action,
                            options,
                            &system_cleanup,
                            step.confirmation,
                            &mut summary,
                            &mut log,
                        )?;
                    }
                }
                Ok(())
            })();
            if let Err((_, error)) = step_result {
                summary.failed_count += 1;
                log.write(&format!("清理步骤失败：{error}"));
            }
        }
    }

    match WindowsSystemMetrics.collect() {
        Ok(after) => {
            let available_bytes_after = after.system_drive.available_bytes;
            let actual_change =
                i128::from(available_bytes_after) - i128::from(available_bytes_before);
            log.write(&format!(
                "磁盘空间对比：清理前剩余 {} 字节，清理后剩余 {} 字节，实际变化 {actual_change:+} 字节。",
                available_bytes_before, available_bytes_after
            ));
        }
        Err(error) => {
            summary.failed_count += 1;
            log.write(&format!("清理后磁盘状态复核失败：{error}"));
        }
    }
    log.write(&summary.status_line());
    let failed = summary.failed_count;
    let succeeded = summary.succeeded_count;
    if failed == 0 {
        Ok(())
    } else if succeeded > 0 {
        Err((1, "清理部分完成；请检查逐项结果和临时日志。".to_owned()))
    } else {
        Err((2, "清理未能完成；请检查逐项结果和临时日志。".to_owned()))
    }
}

#[cfg(windows)]
fn run_cleanup_domain(
    domain: JustCleanCDriveAuditDomain,
    system_drive_root: &str,
    options: &JustCleanCDriveOptions,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut RunLog,
) -> Result<(), (u8, String)> {
    let candidates = scan_domain(domain, system_drive_root, summary, log)?;
    if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
        for candidate in &candidates {
            log.write(&format!(
                "[预览] {}；{} 字节；类别 {}。",
                candidate.path, candidate.byte_count, candidate.category
            ));
        }
        return Ok(());
    }
    quarantine_candidates(&candidates, domain, summary, log)
}

#[cfg(windows)]
fn scan_domain(
    domain: JustCleanCDriveAuditDomain,
    system_drive_root: &str,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut RunLog,
) -> Result<Vec<CleanupCandidate>, (u8, String)> {
    let audit = match domain {
        JustCleanCDriveAuditDomain::Stage1Caches => {
            WindowsJustCleanStage1Audit.collect(system_drive_root)
        }
        JustCleanCDriveAuditDomain::CrashDumps | JustCleanCDriveAuditDomain::IisLogs => {
            WindowsJustCleanStage1ExtrasAudit.collect(system_drive_root)
        }
        JustCleanCDriveAuditDomain::WindowsUpdateCache => {
            WindowsJustCleanStage2UpdateCacheAudit.collect(system_drive_root)
        }
        JustCleanCDriveAuditDomain::Stage3Applications => {
            WindowsJustCleanStage3Audit.collect(system_drive_root)
        }
        JustCleanCDriveAuditDomain::EspIdfDownloads
        | JustCleanCDriveAuditDomain::EspIdfOldToolchains
        | JustCleanCDriveAuditDomain::PythonBytecode
        | JustCleanCDriveAuditDomain::CargoRegistry
        | JustCleanCDriveAuditDomain::MavenRepository
        | JustCleanCDriveAuditDomain::GradleCaches
        | JustCleanCDriveAuditDomain::OrphanNodeModules => {
            WindowsJustCleanStage4Audit.collect_domain(system_drive_root, domain)
        }
    };
    if let Some(error) = audit.configuration_error {
        return Err((2, error));
    }
    if !audit.scan_errors.is_empty() {
        summary.failed_count = summary.failed_count.saturating_add(audit.scan_errors.len());
        for error in &audit.scan_errors {
            log.write(&format!("扫描受限：{error}"));
        }
    }
    let candidates = audit
        .candidates
        .into_iter()
        .filter(|candidate| domain.matches_category(&candidate.category))
        .collect::<Vec<_>>();
    let estimated = candidates.iter().fold(0u64, |total, candidate| {
        total.saturating_add(candidate.byte_count)
    });
    summary.candidate_count = summary.candidate_count.saturating_add(candidates.len());
    summary.estimated_bytes = summary.estimated_bytes.saturating_add(estimated);
    log.write(&format!(
        "扫描完成：{} 个候选，估算 {} 字节。",
        candidates.len(),
        estimated
    ));
    Ok(candidates)
}

#[cfg(windows)]
fn run_esp_idf_old_toolchains(
    domain: JustCleanCDriveAuditDomain,
    system_drive_root: &str,
    options: &JustCleanCDriveOptions,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut RunLog,
) -> Result<(), (u8, String)> {
    let candidates = scan_domain(domain, system_drive_root, summary, log)?;
    let mut selected = Vec::new();
    for candidate in candidates {
        let prompt = format!(
            "{}：{}（估算 {} 字节）",
            JustCleanCDriveConfirmation::EspIdfOldToolchain.prompt(),
            candidate.path,
            candidate.byte_count
        );
        if ask(options, &prompt, log).map_err(|error| (1, error))? {
            if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
                log.write(&format!("[预览] 将清理 {}。", candidate.path));
            } else {
                selected.push(candidate);
            }
        } else {
            log.write(&format!("[保留] {}。", candidate.path));
        }
    }
    if !selected.is_empty() {
        quarantine_candidates(&selected, domain, summary, log)?;
    }
    Ok(())
}

#[cfg(windows)]
fn quarantine_candidates(
    candidates: &[CleanupCandidate],
    domain: JustCleanCDriveAuditDomain,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut RunLog,
) -> Result<(), (u8, String)> {
    if candidates.is_empty() {
        log.write("未发现符合条件的清理候选。");
        return Ok(());
    }
    let result = WindowsCleanupExecutor
        .quarantine(candidates, &OperationId::new().to_string(), false)
        .map_err(|error| (2, error.to_string()))?;
    let mut failed = 0usize;
    for file in &result.files {
        if file.quarantine_path.is_some() {
            summary.succeeded_count += 1;
            summary.quarantined_bytes = summary.quarantined_bytes.saturating_add(file.byte_count);
        } else {
            summary.failed_count += 1;
            failed += 1;
        }
        log.write(&format!(
            "{} [{}]：{}；{} 字节。",
            if file.quarantine_path.is_some() {
                "已隔离"
            } else {
                "失败"
            },
            domain_label(domain),
            file.source_path,
            file.byte_count
        ));
        log.write(&format!("  {}", file.message));
    }
    log.write(&format!(
        "隔离结果：成功 {} 项，失败 {} 项；清单 {}。",
        result.moved_file_count, failed, result.manifest_path
    ));
    if failed > 0 {
        summary.failed_count = summary.failed_count.max(failed);
    }
    Ok(())
}

#[cfg(windows)]
fn run_system_step(
    action: SystemCleanupAction,
    options: JustCleanCDriveOptions,
    provider: &dyn SystemCleanupProvider,
    confirmation: Option<JustCleanCDriveConfirmation>,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut RunLog,
) -> Result<(), (u8, String)> {
    if options.operation_mode() == JustCleanCDriveOperationMode::Preview
        && action == SystemCleanupAction::RunCleanMgr
    {
        log.write("[预览] 将运行 cleanmgr /sagerun:99。 ");
        return Ok(());
    }
    let snapshot = provider
        .inspect_for_action(action)
        .map_err(|error| (1, error.to_string()))?;
    if !system_action_available(&snapshot, action) {
        if action == SystemCleanupAction::DeleteWindowsOld
            && snapshot.windows_old_scan_error.is_some()
        {
            return Err((2, "Windows.old 扫描不完整，已拒绝删除。".to_owned()));
        }
        log.write(&format!("{} 不适用，已跳过。", system_action_label(action)));
        return Ok(());
    }
    if let Some(confirmation) = confirmation {
        let prompt = dynamic_system_prompt(confirmation, &snapshot);
        if !ask(&options, &prompt, log).map_err(|error| (1, error))? {
            log.write(&format!("[保留] {}。", system_action_label(action)));
            return Ok(());
        }
    }
    if options.operation_mode() == JustCleanCDriveOperationMode::Preview {
        log.write(&format!("[预览] 将执行 {}。", system_action_label(action)));
        return Ok(());
    }
    let confirmation_phrase = action.confirmation_phrase();
    if !system_cleanup_authorized(Some(&snapshot), action, true, confirmation_phrase) {
        return Err((2, "系统清理确认无效；未执行操作。".to_owned()));
    }
    let result =
        run_system_cleanup_action(provider, action).map_err(|error| (1, error.to_string()))?;
    log_command_result(system_action_label(action), &result, log);
    if result.succeeded() {
        summary.succeeded_count += 1;
        Ok(())
    } else {
        Err((1, format!("{}未成功。", system_action_label(action))))
    }
}

#[cfg(windows)]
fn system_action_available(snapshot: &SystemCleanupSnapshot, action: SystemCleanupAction) -> bool {
    match action {
        SystemCleanupAction::DeleteOldestShadowCopy => {
            snapshot.shadow_copy_count.is_some_and(|count| count > 1)
        }
        SystemCleanupAction::DisableHibernation => snapshot.hibernation_file_bytes.is_some(),
        SystemCleanupAction::DeleteWindowsOld => {
            snapshot.windows_old_bytes.is_some() && snapshot.windows_old_scan_error.is_none()
        }
        SystemCleanupAction::RunCleanMgr => snapshot.cleanmgr_available,
    }
}

#[cfg(windows)]
fn dynamic_system_prompt(
    confirmation: JustCleanCDriveConfirmation,
    snapshot: &SystemCleanupSnapshot,
) -> String {
    match confirmation {
        JustCleanCDriveConfirmation::ShadowCopies => format!(
            "删除除最新 1 个外的所有旧还原点（当前检测到 {} 个）",
            snapshot.shadow_copy_count.unwrap_or_default()
        ),
        JustCleanCDriveConfirmation::Hibernation => format!(
            "{}（约 {} 字节）",
            confirmation.prompt(),
            snapshot.hibernation_file_bytes.unwrap_or_default()
        ),
        JustCleanCDriveConfirmation::WindowsOld => format!(
            "{}（约 {} 字节）",
            confirmation.prompt(),
            snapshot.windows_old_bytes.unwrap_or_default()
        ),
        _ => confirmation.prompt().to_owned(),
    }
}

#[cfg(windows)]
fn confirm_step(
    step: &JustCleanCDriveStep,
    options: &JustCleanCDriveOptions,
    snapshot: Option<&SystemCleanupSnapshot>,
    log: &mut RunLog,
) -> Result<bool, (u8, String)> {
    let Some(confirmation) = step.confirmation else {
        return Ok(true);
    };
    let prompt = snapshot.map_or_else(
        || confirmation.prompt().to_owned(),
        |snapshot| dynamic_system_prompt(confirmation, snapshot),
    );
    ask(options, &prompt, log).map_err(|error| (1, error))
}

#[cfg(windows)]
fn ask(options: &JustCleanCDriveOptions, prompt: &str, log: &mut RunLog) -> Result<bool, String> {
    if options.unattended {
        log.write(&format!("[无人值守，自动确认] {prompt}"));
        return Ok(true);
    }
    print!("\n{prompt} [y/N] ");
    io::stdout()
        .flush()
        .map_err(|error| format!("写入交互提示失败：{error}"))?;
    let mut response = String::new();
    let bytes_read = io::stdin()
        .read_line(&mut response)
        .map_err(|error| format!("读取交互确认失败：{error}"))?;
    if bytes_read == 0 {
        return Err("交互输入已关闭；为避免误操作，本次清理已停止。".to_owned());
    }
    let response = response.trim_end_matches(['\r', '\n']);
    log.write(&format!(
        "确认响应：{}。",
        if response.is_empty() {
            "默认拒绝"
        } else {
            response
        }
    ));
    Ok(options.accepts_prompt(Some(response)))
}

#[cfg(windows)]
fn domain_label(domain: JustCleanCDriveAuditDomain) -> &'static str {
    match domain {
        JustCleanCDriveAuditDomain::Stage1Caches => "阶段1缓存",
        JustCleanCDriveAuditDomain::CrashDumps => "崩溃转储",
        JustCleanCDriveAuditDomain::IisLogs => "IIS日志",
        JustCleanCDriveAuditDomain::WindowsUpdateCache => "Windows Update缓存",
        JustCleanCDriveAuditDomain::Stage3Applications => "应用缓存",
        JustCleanCDriveAuditDomain::EspIdfDownloads => "ESP-IDF下载缓存",
        JustCleanCDriveAuditDomain::EspIdfOldToolchains => "ESP-IDF旧工具链",
        JustCleanCDriveAuditDomain::PythonBytecode => "Python字节码缓存",
        JustCleanCDriveAuditDomain::CargoRegistry => "Cargo注册表缓存",
        JustCleanCDriveAuditDomain::MavenRepository => "Maven本地仓库",
        JustCleanCDriveAuditDomain::GradleCaches => "Gradle缓存",
        JustCleanCDriveAuditDomain::OrphanNodeModules => "孤儿node_modules",
    }
}

#[cfg(windows)]
fn system_action_label(action: SystemCleanupAction) -> &'static str {
    match action {
        SystemCleanupAction::DeleteOldestShadowCopy => "删除最旧 Shadow Copy",
        SystemCleanupAction::DisableHibernation => "关闭休眠",
        SystemCleanupAction::DeleteWindowsOld => "删除 Windows.old",
        SystemCleanupAction::RunCleanMgr => "运行 cleanmgr 深度清理",
    }
}

#[cfg(windows)]
fn log_command_result(label: &str, result: &impl CommandResultSummary, log: &mut RunLog) {
    log.write(&format!(
        "{label}：退出码 {:?}；耗时 {} 毫秒；超时 {}。",
        result.exit_code(),
        result.elapsed_milliseconds(),
        if result.timed_out() { "是" } else { "否" }
    ));
    for output in [result.stdout(), result.stderr()] {
        if !output.trim().is_empty() {
            log.write(output);
        }
    }
}

#[cfg(windows)]
trait CommandResultSummary {
    fn exit_code(&self) -> Option<i32>;
    fn elapsed_milliseconds(&self) -> u128;
    fn timed_out(&self) -> bool;
    fn stdout(&self) -> &str;
    fn stderr(&self) -> &str;
}

#[cfg(windows)]
impl CommandResultSummary for app_core::system_cleanup::SystemCleanupCommandResult {
    fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }
    fn elapsed_milliseconds(&self) -> u128 {
        self.elapsed_milliseconds
    }
    fn timed_out(&self) -> bool {
        self.timed_out
    }
    fn stdout(&self) -> &str {
        &self.stdout
    }
    fn stderr(&self) -> &str {
        &self.stderr
    }
}

#[cfg(windows)]
impl CommandResultSummary for app_core::component_store_cleanup::ComponentStoreCommandResult {
    fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }
    fn elapsed_milliseconds(&self) -> u128 {
        self.elapsed_milliseconds
    }
    fn timed_out(&self) -> bool {
        self.timed_out
    }
    fn stdout(&self) -> &str {
        &self.stdout
    }
    fn stderr(&self) -> &str {
        &self.stderr
    }
}

struct RunLog {
    writer: Option<BufWriter<File>>,
    path: Option<PathBuf>,
}

impl RunLog {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path = std::env::temp_dir().join(format!(
            "clean-c-drive-{timestamp}-{}.log",
            std::process::id()
        ));
        let writer = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .ok()
            .map(BufWriter::new);
        Self {
            writer,
            path: Some(path),
        }
    }

    fn path(&self) -> Option<&PathBuf> {
        self.writer.as_ref().and(self.path.as_ref())
    }

    fn write(&mut self, line: &str) {
        println!("{line}");
        if let Some(writer) = self.writer.as_mut() {
            let _ = writeln!(writer, "{line}");
            let _ = writer.flush();
        }
    }
}
