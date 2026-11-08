use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DefenderManagementCommand {
    CheckExclusion,
    ValidateMapsConnection,
    TrustCheck,
    ListDynamicSignatures,
    ListCustomAsr,
    DisplayEcsConnection,
    ListQuarantine,
    Osca,
    CollectDiagnostics,
    RestoreQuarantine,
    RemoveDefinitions,
    EnableAntivirus,
}

impl DefenderManagementCommand {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.to_ascii_lowercase().as_str() {
            "checkexclusion" => Self::CheckExclusion,
            "validatemapsconnection" => Self::ValidateMapsConnection,
            "trustcheck" => Self::TrustCheck,
            "listdynamicsignatures" => Self::ListDynamicSignatures,
            "listcustomasr" => Self::ListCustomAsr,
            "displayecsconnection" => Self::DisplayEcsConnection,
            "listquarantine" => Self::ListQuarantine,
            "osca" => Self::Osca,
            "collectdiagnostics" => Self::CollectDiagnostics,
            "restorequarantine" => Self::RestoreQuarantine,
            "removedefinitions" => Self::RemoveDefinitions,
            "enableantivirus" => Self::EnableAntivirus,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CheckExclusion => "CheckExclusion",
            Self::ValidateMapsConnection => "ValidateMapsConnection",
            Self::TrustCheck => "TrustCheck",
            Self::ListDynamicSignatures => "ListDynamicSignatures",
            Self::ListCustomAsr => "ListCustomAsr",
            Self::DisplayEcsConnection => "DisplayEcsConnection",
            Self::ListQuarantine => "ListQuarantine",
            Self::Osca => "Osca",
            Self::CollectDiagnostics => "CollectDiagnostics",
            Self::RestoreQuarantine => "RestoreQuarantine",
            Self::RemoveDefinitions => "RemoveDefinitions",
            Self::EnableAntivirus => "EnableAntivirus",
        }
    }

    pub fn modifies_state(self) -> bool {
        matches!(
            self,
            Self::CollectDiagnostics
                | Self::RestoreQuarantine
                | Self::RemoveDefinitions
                | Self::EnableAntivirus
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DefenderManagementRequest {
    pub command: Option<DefenderManagementCommand>,
    pub target_path: Option<String>,
    pub threat_name: Option<String>,
    pub restore_all: bool,
    pub restore_location: Option<String>,
    pub definition_action: Option<String>,
    pub dlp_trace: bool,
    pub support_log_location: Option<String>,
    pub apply: bool,
    pub confirmation_phrase: Option<String>,
}

impl DefenderManagementRequest {
    pub fn validate_and_build_arguments(&self) -> Result<Vec<String>, AppError> {
        let command = self
            .command
            .ok_or_else(|| AppError::new("DefenderCommand 是必需参数。"))?;
        if command.modifies_state()
            && (!self.apply || self.confirmation_phrase.as_deref() != Some("DEFENDER-MANAGE"))
        {
            return Err(AppError::new(
                "此 Defender 命令会修改系统，必须同时提供 -Apply 和确认短语 DEFENDER-MANAGE。",
            ));
        }

        let target = nonempty(self.target_path.as_deref());
        let threat = nonempty(self.threat_name.as_deref());
        let restore_location = nonempty(self.restore_location.as_deref());
        let support_location = nonempty(self.support_log_location.as_deref());
        let definition_action = nonempty(self.definition_action.as_deref());
        let no_common = self.restore_all
            || restore_location.is_some()
            || definition_action.is_some()
            || self.dlp_trace
            || support_location.is_some();
        let mut arguments = Vec::new();
        match command {
            DefenderManagementCommand::CheckExclusion => {
                require_only(target.is_some() && !no_common && threat.is_none(), command)?;
                arguments.extend([
                    "-CheckExclusion".to_owned(),
                    "-Path".to_owned(),
                    target.unwrap().to_owned(),
                ]);
            }
            DefenderManagementCommand::ValidateMapsConnection => {
                require_no_options(target, threat, no_common, command)?;
                arguments.push("-ValidateMapsConnection".to_owned());
            }
            DefenderManagementCommand::TrustCheck => {
                require_only(target.is_some() && threat.is_none() && !no_common, command)?;
                arguments.extend([
                    "-TrustCheck".to_owned(),
                    "-File".to_owned(),
                    target.unwrap().to_owned(),
                ]);
            }
            DefenderManagementCommand::ListDynamicSignatures
            | DefenderManagementCommand::ListCustomAsr
            | DefenderManagementCommand::DisplayEcsConnection
            | DefenderManagementCommand::ListQuarantine
            | DefenderManagementCommand::Osca => {
                require_no_options(target, threat, no_common, command)?;
                arguments.push(
                    match command {
                        DefenderManagementCommand::ListDynamicSignatures => {
                            "-ListAllDynamicSignatures"
                        }
                        DefenderManagementCommand::ListCustomAsr => "-ListCustomASR",
                        DefenderManagementCommand::DisplayEcsConnection => "-DisplayECSConnection",
                        DefenderManagementCommand::ListQuarantine => {
                            arguments.extend(["-Restore".to_owned(), "-ListAll".to_owned()]);
                            return Ok(arguments);
                        }
                        DefenderManagementCommand::Osca => "-OSCA",
                        _ => unreachable!(),
                    }
                    .to_owned(),
                );
            }
            DefenderManagementCommand::CollectDiagnostics => {
                require_only(
                    threat.is_none()
                        && !self.restore_all
                        && restore_location.is_none()
                        && definition_action.is_none()
                        && target.is_none(),
                    command,
                )?;
                arguments.push("-GetFiles".to_owned());
                if self.dlp_trace {
                    arguments.push("-DlpTrace".to_owned());
                }
                if let Some(path) = support_location {
                    arguments.extend(["-SupportLogLocation".to_owned(), path.to_owned()]);
                }
            }
            DefenderManagementCommand::RestoreQuarantine => {
                require_only(
                    !(threat.is_some() && target.is_some())
                        && (threat.is_some() || target.is_some())
                        && definition_action.is_none()
                        && !self.dlp_trace
                        && support_location.is_none(),
                    command,
                )?;
                arguments.push("-Restore".to_owned());
                if let Some(name) = threat {
                    arguments.extend(["-Name".to_owned(), name.to_owned()]);
                    if self.restore_all {
                        arguments.push("-All".to_owned());
                    }
                } else {
                    if self.restore_all {
                        return Err(AppError::new("RestoreAll 仅在使用 ThreatName 时有效。"));
                    }
                    arguments.extend(["-FilePath".to_owned(), target.unwrap().to_owned()]);
                }
                if let Some(path) = restore_location {
                    arguments.extend(["-Path".to_owned(), path.to_owned()]);
                }
            }
            DefenderManagementCommand::RemoveDefinitions => {
                require_only(
                    target.is_none()
                        && threat.is_none()
                        && !self.restore_all
                        && restore_location.is_none()
                        && !self.dlp_trace
                        && support_location.is_none(),
                    command,
                )?;
                arguments.push("-RemoveDefinitions".to_owned());
                if let Some(action) = definition_action {
                    let flag = match action.to_ascii_lowercase().as_str() {
                        "all" => "-All",
                        "dynamicsignatures" => "-DynamicSignatures",
                        "engine" => "-Engine",
                        _ => {
                            return Err(AppError::new(
                                "DefinitionAction 必须为 All、DynamicSignatures 或 Engine。",
                            ));
                        }
                    };
                    arguments.push(flag.to_owned());
                }
            }
            DefenderManagementCommand::EnableAntivirus => {
                require_no_options(target, threat, no_common, command)?;
                arguments.push("-WdEnable".to_owned());
            }
        }
        Ok(arguments)
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

fn require_only(valid: bool, command: DefenderManagementCommand) -> Result<(), AppError> {
    if valid {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "{command} 的参数组合无效或包含不支持的参数。",
            command = command.as_str()
        )))
    }
}

fn require_no_options(
    target: Option<&str>,
    threat: Option<&str>,
    common_options: bool,
    command: DefenderManagementCommand,
) -> Result<(), AppError> {
    require_only(
        target.is_none() && threat.is_none() && !common_options,
        command,
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderManagementResult {
    pub command: DefenderManagementCommand,
    pub executable_path: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub elapsed: Duration,
    pub timed_out: bool,
    pub cancelled: bool,
}

pub trait DefenderManagementProvider: Send + Sync {
    fn execute(
        &self,
        request: &DefenderManagementRequest,
        cancellation: &CancellationToken,
    ) -> Result<DefenderManagementResult, AppError>;
}

#[cfg(test)]
mod tests {
    use super::{DefenderManagementCommand as Command, DefenderManagementRequest as Request};

    #[test]
    fn builds_read_only_mpcmdrun_arguments() {
        let request = Request {
            command: Some(Command::CheckExclusion),
            target_path: Some(r"C:\Tools\Defender Data".to_owned()),
            ..Request::default()
        };
        assert_eq!(
            request.validate_and_build_arguments().unwrap(),
            ["-CheckExclusion", "-Path", r"C:\Tools\Defender Data"]
        );
        assert_eq!(
            Request {
                command: Some(Command::ListQuarantine),
                ..Request::default()
            }
            .validate_and_build_arguments()
            .unwrap(),
            ["-Restore", "-ListAll"]
        );
        for (command, expected) in [
            (Command::ValidateMapsConnection, "-ValidateMapsConnection"),
            (Command::ListDynamicSignatures, "-ListAllDynamicSignatures"),
            (Command::ListCustomAsr, "-ListCustomASR"),
            (Command::DisplayEcsConnection, "-DisplayECSConnection"),
            (Command::Osca, "-OSCA"),
        ] {
            assert_eq!(
                Request {
                    command: Some(command),
                    ..Request::default()
                }
                .validate_and_build_arguments()
                .unwrap(),
                [expected]
            );
        }
        let trust = Request {
            command: Some(Command::TrustCheck),
            target_path: Some("C:\\sample.exe".to_owned()),
            ..Request::default()
        };
        assert_eq!(
            trust.validate_and_build_arguments().unwrap(),
            ["-TrustCheck", "-File", "C:\\sample.exe"]
        );
    }

    #[test]
    fn builds_confirmed_write_arguments_with_exact_legacy_order() {
        let authorized = |command| Request {
            command: Some(command),
            apply: true,
            confirmation_phrase: Some("DEFENDER-MANAGE".to_owned()),
            ..Request::default()
        };
        let mut collect = authorized(Command::CollectDiagnostics);
        collect.dlp_trace = true;
        collect.support_log_location = Some("C:\\Reports".to_owned());
        assert_eq!(
            collect.validate_and_build_arguments().unwrap(),
            [
                "-GetFiles",
                "-DlpTrace",
                "-SupportLogLocation",
                "C:\\Reports"
            ]
        );
        let mut restore = authorized(Command::RestoreQuarantine);
        restore.threat_name = Some("Threat.A".to_owned());
        restore.restore_all = true;
        restore.restore_location = Some("D:\\Restore".to_owned());
        assert_eq!(
            restore.validate_and_build_arguments().unwrap(),
            [
                "-Restore",
                "-Name",
                "Threat.A",
                "-All",
                "-Path",
                "D:\\Restore"
            ]
        );
        let mut remove = authorized(Command::RemoveDefinitions);
        remove.definition_action = Some("DynamicSignatures".to_owned());
        assert_eq!(
            remove.validate_and_build_arguments().unwrap(),
            ["-RemoveDefinitions", "-DynamicSignatures"]
        );
    }

    #[test]
    fn requires_apply_and_exact_confirmation_for_state_changes() {
        let request = Request {
            command: Some(Command::EnableAntivirus),
            ..Request::default()
        };
        assert!(request.validate_and_build_arguments().is_err());
        let authorized = Request {
            apply: true,
            confirmation_phrase: Some("DEFENDER-MANAGE".to_owned()),
            ..request
        };
        assert_eq!(
            authorized.validate_and_build_arguments().unwrap(),
            ["-WdEnable"]
        );
    }

    #[test]
    fn rejects_mismatched_parameters_and_quarantine_overselection() {
        assert!(Request {
            command: Some(Command::ValidateMapsConnection),
            target_path: Some("C:\\file.exe".to_owned()),
            ..Request::default()
        }
        .validate_and_build_arguments()
        .is_err());
        let restore_all_by_path = Request {
            command: Some(Command::RestoreQuarantine),
            target_path: Some("C:\\quarantined.exe".to_owned()),
            apply: true,
            confirmation_phrase: Some("DEFENDER-MANAGE".to_owned()),
            restore_all: true,
            ..Request::default()
        };
        assert!(restore_all_by_path.validate_and_build_arguments().is_err());
    }
}
