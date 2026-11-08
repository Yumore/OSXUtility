use crate::system_cleanup::SystemCleanupAction;

/// Command-line switches supported by the bundled `clean-c-drive.ps1` profile.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct JustCleanCDriveOptions {
    pub dry_run: bool,
    pub unattended: bool,
    pub developer_mode: bool,
}

impl JustCleanCDriveOptions {
    /// Parses the old PowerShell switch names. PowerShell parameter names are
    /// case-insensitive; values and unknown switches were never accepted.
    pub fn parse<I, S>(arguments: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut options = Self::default();
        for argument in arguments {
            let argument = argument.as_ref();
            let Some(name) = argument.strip_prefix('-') else {
                return Err(usage_error().to_owned());
            };
            if name.is_empty() || name.starts_with('-') || name.contains('=') {
                return Err(usage_error().to_owned());
            }
            if name.eq_ignore_ascii_case("DryRun") {
                options.dry_run = true;
            } else if name.eq_ignore_ascii_case("Unattended") {
                options.unattended = true;
            } else if name.eq_ignore_ascii_case("Dev") {
                options.developer_mode = true;
            } else {
                return Err(format!(
                    "不支持的 just-clean-c-drive 参数：{argument}；{}",
                    usage_error()
                ));
            }
        }
        Ok(options)
    }

    pub const fn operation_mode(self) -> JustCleanCDriveOperationMode {
        if self.dry_run {
            JustCleanCDriveOperationMode::Preview
        } else {
            JustCleanCDriveOperationMode::Execute
        }
    }

    pub const fn includes_phase(self, phase: JustCleanCDrivePhase) -> bool {
        !matches!(phase, JustCleanCDrivePhase::Developer) || self.developer_mode
    }

    pub fn phases(self) -> Vec<JustCleanCDrivePhase> {
        JustCleanCDrivePhase::ALL
            .into_iter()
            .filter(|phase| self.includes_phase(*phase))
            .collect()
    }

    /// Mirrors the legacy console `Ask`: `-Unattended` accepts every prompt,
    /// while interactive input accepts only a single Y/y. An empty line is the
    /// safe `[y/N]` default and therefore rejects the operation.
    pub fn accepts_prompt(self, response: Option<&str>) -> bool {
        self.unattended || response.is_some_and(|answer| answer.eq_ignore_ascii_case("y"))
    }

    /// PromptBridge's old protocol accepts the exact word `yes` after trimming
    /// whitespace; keep that separate from the legacy console `[y/N]` parser.
    pub fn accepts_prompt_bridge(self, response: Option<&str>) -> bool {
        self.unattended || response.is_some_and(|answer| answer.trim().eq_ignore_ascii_case("yes"))
    }

    pub const fn mode_label(self) -> &'static str {
        match (self.dry_run, self.unattended, self.developer_mode) {
            (false, false, false) => "Interactive(交互确认)",
            (true, false, false) => "DryRun(仅预览)",
            (false, true, false) => "Unattended(无人值守)",
            (false, false, true) => "Dev(开发者模式)",
            (true, true, false) => "DryRun(仅预览) | Unattended(无人值守)",
            (true, false, true) => "DryRun(仅预览) | Dev(开发者模式)",
            (false, true, true) => "Unattended(无人值守) | Dev(开发者模式)",
            (true, true, true) => "DryRun(仅预览) | Unattended(无人值守) | Dev(开发者模式)",
        }
    }
}

pub const fn usage_error() -> &'static str {
    "用法：just-clean-c-drive [-DryRun] [-Unattended] [-Dev]"
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustCleanCDriveOperationMode {
    Preview,
    Execute,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustCleanCDrivePhase {
    Safety,
    DeepSystem,
    Applications,
    Developer,
}

impl JustCleanCDrivePhase {
    pub const ALL: [Self; 4] = [
        Self::Safety,
        Self::DeepSystem,
        Self::Applications,
        Self::Developer,
    ];

    pub const fn number(self) -> u8 {
        match self {
            Self::Safety => 1,
            Self::DeepSystem => 2,
            Self::Applications => 3,
            Self::Developer => 4,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Safety => "安全层",
            Self::DeepSystem => "系统深度层",
            Self::Applications => "应用层缓存",
            Self::Developer => "开发者专项",
        }
    }

    pub const fn prompt(self) -> &'static str {
        match self {
            Self::Safety => "执行阶段 1（安全，可放心清理）",
            Self::DeepSystem => "执行阶段 2（不可逆操作较多，每项会单独询问）",
            Self::Applications => "执行阶段 3（应用层缓存）",
            Self::Developer => "执行阶段 4（开发者专项，扫描可能较慢）",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustCleanCDriveAuditDomain {
    Stage1Caches,
    CrashDumps,
    IisLogs,
    WindowsUpdateCache,
    Stage3Applications,
    EspIdfDownloads,
    EspIdfOldToolchains,
    PythonBytecode,
    CargoRegistry,
    MavenRepository,
    GradleCaches,
    OrphanNodeModules,
}

impl JustCleanCDriveAuditDomain {
    /// Restricts a shared audit result to the exact legacy step whose prompt
    /// was accepted. This also separates the old combined crash/IIS provider.
    pub fn matches_category(self, category: &str) -> bool {
        match self {
            Self::Stage1Caches => {
                category.starts_with("JustCleanStage1.")
                    && !category.starts_with("JustCleanStage1.CrashDumps.")
                    && category != "JustCleanStage1.IisLogs"
            }
            Self::CrashDumps => category.starts_with("JustCleanStage1.CrashDumps."),
            Self::IisLogs => category == "JustCleanStage1.IisLogs",
            Self::WindowsUpdateCache => category.starts_with("JustCleanStage2.WindowsUpdate."),
            Self::Stage3Applications => category.starts_with("JustCleanStage3."),
            Self::EspIdfDownloads => category == "JustCleanStage4.Espressif.Downloads",
            Self::EspIdfOldToolchains => category == "JustCleanStage4.Espressif.OldToolchain",
            Self::PythonBytecode => category == "JustCleanStage4.Python.PyCache",
            Self::CargoRegistry => category.starts_with("JustCleanStage4.Cargo.Registry"),
            Self::MavenRepository => category == "JustCleanStage4.Maven.Repository",
            Self::GradleCaches => category.starts_with("JustCleanStage4.Gradle."),
            Self::OrphanNodeModules => category == "JustCleanStage4.NodeModules.Orphan",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustCleanCDriveConfirmation {
    CrashDumps,
    IisLogs,
    WindowsUpdateCache,
    ComponentStore,
    ShadowCopies,
    Hibernation,
    WindowsOld,
    EspIdfDownloads,
    EspIdfOldToolchain,
    PythonBytecodeScan,
    CargoRegistry,
    MavenRepository,
    GradleCaches,
    OrphanNodeModulesScan,
    OrphanNodeModulesDelete,
}

impl JustCleanCDriveConfirmation {
    pub const fn prompt(self) -> &'static str {
        match self {
            Self::CrashDumps => "清理系统崩溃转储文件（.dmp）？调试完成后可安全删除",
            Self::IisLogs => "清理 IIS 日志文件？（如果你不部署 Web 服务可安全删除）",
            Self::WindowsUpdateCache => {
                "清理 Windows Update 下载缓存（SoftwareDistribution\\Download）？"
            }
            Self::ComponentStore => {
                "执行 DISM /StartComponentCleanup（可释放 2~8 GB，耗时约 5~15 分钟）"
            }
            Self::ShadowCopies => "删除除最新 1 个外的旧系统还原点",
            Self::Hibernation => "关闭休眠功能并释放 hiberfil.sys；快速启动也会被禁用",
            Self::WindowsOld => "确认永久删除 Windows.old 系统升级回退文件",
            Self::EspIdfDownloads => "清理 ESP-IDF dist 下载缓存（不影响已安装工具链）？",
            Self::EspIdfOldToolchain => "删除此 ESP-IDF 旧版工具链？（每个工具保留最新版）",
            Self::PythonBytecodeScan => {
                "扫描并清理用户目录中的所有 __pycache__ 目录（可能需 1~2 分钟）"
            }
            Self::CargoRegistry => "清理 Cargo 注册表缓存（不影响已编译 crate）？",
            Self::MavenRepository => "清理 Maven 本地仓库（需要时会重新下载）？",
            Self::GradleCaches => "清理 Gradle 缓存与包装器？",
            Self::OrphanNodeModulesScan => {
                "扫描用户目录下没有 package.json 上级目录的 node_modules（可能需 2~5 分钟）"
            }
            Self::OrphanNodeModulesDelete => "删除扫描发现的孤儿 node_modules？",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JustCleanCDriveAction {
    CleanupFiles(JustCleanCDriveAuditDomain),
    ScanFiles(JustCleanCDriveAuditDomain),
    QuarantineScannedFiles(JustCleanCDriveAuditDomain),
    EmptyRecycleBin,
    RunCleanMgr,
    RunComponentStoreCleanup,
    DeleteOldestShadowCopy,
    DisableHibernation,
    DeleteWindowsOld,
}

impl JustCleanCDriveAction {
    pub const fn system_cleanup_action(self) -> Option<SystemCleanupAction> {
        match self {
            Self::RunCleanMgr => Some(SystemCleanupAction::RunCleanMgr),
            Self::DeleteOldestShadowCopy => Some(SystemCleanupAction::DeleteOldestShadowCopy),
            Self::DisableHibernation => Some(SystemCleanupAction::DisableHibernation),
            Self::DeleteWindowsOld => Some(SystemCleanupAction::DeleteWindowsOld),
            Self::CleanupFiles(_)
            | Self::ScanFiles(_)
            | Self::QuarantineScannedFiles(_)
            | Self::EmptyRecycleBin
            | Self::RunComponentStoreCleanup => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JustCleanCDriveStep {
    pub phase: JustCleanCDrivePhase,
    pub action: JustCleanCDriveAction,
    pub confirmation: Option<JustCleanCDriveConfirmation>,
}

pub fn build_just_clean_c_drive_steps(options: JustCleanCDriveOptions) -> Vec<JustCleanCDriveStep> {
    use JustCleanCDriveAction as Action;
    use JustCleanCDriveAuditDomain as Audit;
    use JustCleanCDriveConfirmation as Confirm;
    use JustCleanCDrivePhase as Phase;

    let mut steps = vec![
        step(
            Phase::Safety,
            Action::CleanupFiles(Audit::Stage1Caches),
            None,
        ),
        step(
            Phase::Safety,
            Action::CleanupFiles(Audit::CrashDumps),
            Some(Confirm::CrashDumps),
        ),
        step(
            Phase::Safety,
            Action::CleanupFiles(Audit::IisLogs),
            Some(Confirm::IisLogs),
        ),
        step(Phase::Safety, Action::EmptyRecycleBin, None),
        step(Phase::Safety, Action::RunCleanMgr, None),
        step(
            Phase::DeepSystem,
            Action::CleanupFiles(Audit::WindowsUpdateCache),
            Some(Confirm::WindowsUpdateCache),
        ),
        step(
            Phase::DeepSystem,
            Action::RunComponentStoreCleanup,
            Some(Confirm::ComponentStore),
        ),
        step(
            Phase::DeepSystem,
            Action::DeleteOldestShadowCopy,
            Some(Confirm::ShadowCopies),
        ),
        step(
            Phase::DeepSystem,
            Action::DisableHibernation,
            Some(Confirm::Hibernation),
        ),
        step(
            Phase::DeepSystem,
            Action::DeleteWindowsOld,
            Some(Confirm::WindowsOld),
        ),
        step(
            Phase::Applications,
            Action::CleanupFiles(Audit::Stage3Applications),
            None,
        ),
    ];
    if options.developer_mode {
        steps.extend([
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::EspIdfDownloads),
                Some(Confirm::EspIdfDownloads),
            ),
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::EspIdfOldToolchains),
                Some(Confirm::EspIdfOldToolchain),
            ),
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::PythonBytecode),
                Some(Confirm::PythonBytecodeScan),
            ),
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::CargoRegistry),
                Some(Confirm::CargoRegistry),
            ),
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::MavenRepository),
                Some(Confirm::MavenRepository),
            ),
            step(
                Phase::Developer,
                Action::CleanupFiles(Audit::GradleCaches),
                Some(Confirm::GradleCaches),
            ),
            step(
                Phase::Developer,
                Action::ScanFiles(Audit::OrphanNodeModules),
                Some(Confirm::OrphanNodeModulesScan),
            ),
            step(
                Phase::Developer,
                Action::QuarantineScannedFiles(Audit::OrphanNodeModules),
                Some(Confirm::OrphanNodeModulesDelete),
            ),
        ]);
    }
    steps
}

const fn step(
    phase: JustCleanCDrivePhase,
    action: JustCleanCDriveAction,
    confirmation: Option<JustCleanCDriveConfirmation>,
) -> JustCleanCDriveStep {
    JustCleanCDriveStep {
        phase,
        action,
        confirmation,
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JustCleanCDriveRunSummary {
    pub preview: bool,
    pub phase_count: usize,
    pub skipped_phase_count: usize,
    pub candidate_count: usize,
    pub estimated_bytes: u64,
    pub succeeded_count: usize,
    pub failed_count: usize,
    pub quarantined_bytes: u64,
}

impl JustCleanCDriveRunSummary {
    /// Reports estimated candidate bytes separately from bytes moved to the
    /// recoverable quarantine; quarantine does not necessarily free disk space.
    pub fn status_line(&self) -> String {
        format!(
            "{}：阶段 {} 个、跳过 {} 个；候选 {} 项，估算 {} 字节；成功 {} 项，失败 {} 项，移入隔离 {} 字节。",
            if self.preview {
                "预览完成"
            } else {
                "清理完成"
            },
            self.phase_count,
            self.skipped_phase_count,
            self.candidate_count,
            self.estimated_bytes,
            self.succeeded_count,
            self.failed_count,
            self.quarantined_bytes
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_just_clean_c_drive_steps, JustCleanCDriveAction, JustCleanCDriveAuditDomain,
        JustCleanCDriveOperationMode, JustCleanCDriveOptions, JustCleanCDrivePhase,
        JustCleanCDriveRunSummary,
    };

    #[test]
    fn parses_legacy_switches_case_insensitively_and_defaults_to_interactive() {
        assert_eq!(
            JustCleanCDriveOptions::parse(Vec::<String>::new()).unwrap(),
            JustCleanCDriveOptions::default()
        );
        assert_eq!(
            JustCleanCDriveOptions::parse(["-dRyRuN", "-UNATTENDED", "-dev"]).unwrap(),
            JustCleanCDriveOptions {
                dry_run: true,
                unattended: true,
                developer_mode: true,
            }
        );
    }

    #[test]
    fn rejects_values_and_unknown_switches_instead_of_ignoring_them() {
        assert!(JustCleanCDriveOptions::parse(["-DryRun=true"]).is_err());
        assert!(JustCleanCDriveOptions::parse(["-Unknown"]).is_err());
    }

    #[test]
    fn dry_run_still_requires_interactive_answers_but_unattended_accepts_every_prompt() {
        let preview = JustCleanCDriveOptions {
            dry_run: true,
            ..JustCleanCDriveOptions::default()
        };
        assert_eq!(
            preview.operation_mode(),
            JustCleanCDriveOperationMode::Preview
        );
        assert!(!preview.accepts_prompt(None));
        assert!(!preview.accepts_prompt(Some("")));
        assert!(preview.accepts_prompt(Some("Y")));
        assert!(preview.accepts_prompt(Some("y")));
        assert!(!preview.accepts_prompt(Some("yes")));
        assert!(!preview.accepts_prompt(Some("n")));
        assert!(!preview.accepts_prompt_bridge(Some("")));
        assert!(preview.accepts_prompt_bridge(Some(" yes \n")));
        assert!(!preview.accepts_prompt_bridge(Some("y")));

        let unattended = JustCleanCDriveOptions {
            unattended: true,
            ..preview
        };
        assert!(unattended.accepts_prompt(None));
        assert!(unattended.accepts_prompt(Some("n")));
    }

    #[test]
    fn developer_phase_and_steps_are_opt_in() {
        let standard = JustCleanCDriveOptions::default();
        assert_eq!(
            standard.phases(),
            [
                JustCleanCDrivePhase::Safety,
                JustCleanCDrivePhase::DeepSystem,
                JustCleanCDrivePhase::Applications,
            ]
        );
        assert!(!standard.includes_phase(JustCleanCDrivePhase::Developer));
        assert!(build_just_clean_c_drive_steps(standard)
            .iter()
            .all(|step| step.phase != JustCleanCDrivePhase::Developer));

        let developer = JustCleanCDriveOptions {
            developer_mode: true,
            ..standard
        };
        assert!(developer.includes_phase(JustCleanCDrivePhase::Developer));
        let steps = build_just_clean_c_drive_steps(developer);
        assert!(steps.iter().any(|step| step.action
            == JustCleanCDriveAction::ScanFiles(JustCleanCDriveAuditDomain::OrphanNodeModules)));
        assert!(steps.iter().any(|step| step.action
            == JustCleanCDriveAction::QuarantineScannedFiles(
                JustCleanCDriveAuditDomain::OrphanNodeModules
            )));
    }

    #[test]
    fn audit_domains_separate_special_prompts_from_the_combined_legacy_provider() {
        assert!(
            JustCleanCDriveAuditDomain::Stage1Caches.matches_category("JustCleanStage1.UserTemp")
        );
        assert!(!JustCleanCDriveAuditDomain::Stage1Caches
            .matches_category("JustCleanStage1.CrashDumps.Minidump"));
        assert!(JustCleanCDriveAuditDomain::CrashDumps
            .matches_category("JustCleanStage1.CrashDumps.MemoryDump"));
        assert!(JustCleanCDriveAuditDomain::IisLogs.matches_category("JustCleanStage1.IisLogs"));
        assert!(JustCleanCDriveAuditDomain::WindowsUpdateCache
            .matches_category("JustCleanStage2.WindowsUpdate.DownloadCache"));
    }

    #[test]
    fn maps_existing_system_actions_and_distinguishes_estimated_from_quarantined_bytes() {
        let steps = build_just_clean_c_drive_steps(JustCleanCDriveOptions::default());
        assert!(steps.iter().any(|step| {
            step.action.system_cleanup_action()
                == Some(crate::system_cleanup::SystemCleanupAction::RunCleanMgr)
        }));
        let summary = JustCleanCDriveRunSummary {
            preview: false,
            candidate_count: 2,
            estimated_bytes: 100,
            quarantined_bytes: 80,
            ..JustCleanCDriveRunSummary::default()
        };
        let text = summary.status_line();
        assert!(text.contains("估算 100 字节"));
        assert!(text.contains("移入隔离 80 字节"));
    }
}
