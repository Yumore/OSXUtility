use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::net::IpAddr;
use std::str::FromStr;

pub const HTCONDOR_WINDOWS_CHANNEL: &str = "current";
pub const HTCONDOR_WINDOWS_PACKAGE_NAME: &str = "condor-Windows-x64.msi";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComputeNodeRole {
    CentralManager,
    Execute,
}

impl ComputeNodeRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CentralManager => "主节点",
            Self::Execute => "执行节点",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComputeSharingPreflight {
    pub is_windows: bool,
    pub is_supported_architecture: bool,
    pub architecture: String,
    pub is_administrator: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComputeSharingRequest {
    pub role: ComputeNodeRole,
    pub central_manager: Option<String>,
}

impl ComputeSharingRequest {
    pub fn validate(&self) -> Result<(), AppError> {
        match (self.role, self.central_manager.as_deref()) {
            (ComputeNodeRole::CentralManager, None) => Ok(()),
            (ComputeNodeRole::CentralManager, Some(_)) => {
                Err(AppError::new("主节点安装不应指定其他主节点地址。"))
            }
            (ComputeNodeRole::Execute, Some(address)) => validate_manager_address(address),
            (ComputeNodeRole::Execute, None) => {
                Err(AppError::new("执行节点必须指定主节点主机名或 IP 地址。"))
            }
        }
    }

    pub fn install_plan(
        &self,
        architecture: &str,
        computer_name: &str,
    ) -> Result<ComputeSharingInstallPlan, AppError> {
        self.validate()?;
        if !architecture.eq_ignore_ascii_case("x64") {
            return Err(AppError::new(format!(
                "HTCondor 官方 Windows MSI 仅支持 x64；当前原生架构为 {architecture}。"
            )));
        }

        let (central_manager, msi_properties) = match self.role {
            ComputeNodeRole::CentralManager => {
                if computer_name.is_empty() {
                    return Err(AppError::new(
                        "无法读取当前设备名，不能配置 HTCondor 主节点。",
                    ));
                }
                if computer_name.len() > 15
                    || !computer_name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                {
                    return Err(AppError::new(
                        "当前设备名不符合安全的 HTCondor 主机名格式，未启动 MSI。",
                    ));
                }
                (
                    computer_name.to_owned(),
                    vec![
                        "NEWPOOL=Y".to_owned(),
                        format!("POOLNAME={computer_name}"),
                        format!("POOLHOSTNAME={computer_name}"),
                        "SUBMITJOBS=Y".to_owned(),
                        "RUNJOBS=N".to_owned(),
                    ],
                )
            }
            ComputeNodeRole::Execute => {
                let manager = self
                    .central_manager
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                (
                    manager.clone(),
                    vec![
                        "NEWPOOL=N".to_owned(),
                        format!("POOLHOSTNAME={manager}"),
                        "SUBMITJOBS=N".to_owned(),
                        "RUNJOBS=C".to_owned(),
                        "VACATEJOBS=Y".to_owned(),
                    ],
                )
            }
        };

        let download_base = format!(
            "https://htcss-downloads.chtc.wisc.edu/tarball/{}/current",
            HTCONDOR_WINDOWS_CHANNEL
        );
        Ok(ComputeSharingInstallPlan {
            architecture: architecture.to_owned(),
            channel: HTCONDOR_WINDOWS_CHANNEL.to_owned(),
            role: self.role,
            central_manager,
            checksum_url: format!("{download_base}/sha256sum.txt"),
            installer_url: format!("{download_base}/{HTCONDOR_WINDOWS_PACKAGE_NAME}"),
            msi_properties,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComputeSharingInstallPlan {
    pub architecture: String,
    pub channel: String,
    pub role: ComputeNodeRole,
    pub central_manager: String,
    pub checksum_url: String,
    pub installer_url: String,
    pub msi_properties: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComputeSharingOutcome {
    pub role: ComputeNodeRole,
    pub central_manager: String,
    pub installer_sha256: String,
    pub installer_version_channel: String,
    pub exit_code: i32,
    pub log_path: String,
    pub msi_log_path: String,
    pub message: String,
}

pub trait ComputeSharingProvider: Send + Sync {
    fn preflight(&self) -> Result<ComputeSharingPreflight, AppError>;
    fn install(
        &self,
        request: &ComputeSharingRequest,
        cancellation: &CancellationToken,
    ) -> Result<ComputeSharingOutcome, AppError>;
}

fn validate_manager_address(address: &str) -> Result<(), AppError> {
    let address = address.trim();
    if address.is_empty() || address.len() > 253 || address.chars().any(char::is_whitespace) {
        return Err(AppError::new("主节点地址为空、过长或包含空白字符。"));
    }
    if IpAddr::from_str(address).is_ok() {
        return Ok(());
    }

    let hostname = address.strip_suffix('.').unwrap_or(address);
    let valid = !hostname.is_empty()
        && hostname.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    if valid {
        Ok(())
    } else {
        Err(AppError::new("主节点地址必须是有效主机名或 IP 地址。"))
    }
}

#[cfg(test)]
mod tests {
    use super::{ComputeNodeRole, ComputeSharingRequest, HTCONDOR_WINDOWS_PACKAGE_NAME};

    #[test]
    fn builds_a_pure_central_manager_install_plan() {
        let plan = ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: None,
        }
        .install_plan("x64", "DESKTOP-01")
        .unwrap();

        assert_eq!(plan.architecture, "x64");
        assert_eq!(plan.channel, "current");
        assert_eq!(plan.central_manager, "DESKTOP-01");
        assert_eq!(
            plan.checksum_url,
            "https://htcss-downloads.chtc.wisc.edu/tarball/current/current/sha256sum.txt"
        );
        assert_eq!(
            plan.installer_url,
            format!(
                "https://htcss-downloads.chtc.wisc.edu/tarball/current/current/{HTCONDOR_WINDOWS_PACKAGE_NAME}"
            )
        );
        assert_eq!(
            plan.msi_properties,
            [
                "NEWPOOL=Y",
                "POOLNAME=DESKTOP-01",
                "POOLHOSTNAME=DESKTOP-01",
                "SUBMITJOBS=Y",
                "RUNJOBS=N"
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn builds_a_pure_execute_install_plan_and_rejects_invalid_plan_inputs() {
        let plan = ComputeSharingRequest {
            role: ComputeNodeRole::Execute,
            central_manager: Some(" condor-main.lan ".to_owned()),
        }
        .install_plan("X64", "ignored-local-name")
        .unwrap();
        assert_eq!(plan.central_manager, "condor-main.lan");
        assert_eq!(
            plan.msi_properties,
            [
                "NEWPOOL=N",
                "POOLHOSTNAME=condor-main.lan",
                "SUBMITJOBS=N",
                "RUNJOBS=C",
                "VACATEJOBS=Y"
            ]
            .map(str::to_owned)
        );
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: None,
        }
        .install_plan("arm64", "DESKTOP-01")
        .is_err());
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: None,
        }
        .install_plan("x64", "INVALID;RUNJOBS=Y")
        .is_err());
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: None,
        }
        .install_plan("x64", "")
        .is_err());
    }

    #[test]
    fn validates_node_roles_and_manager_addresses() {
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: None,
        }
        .validate()
        .is_ok());
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::Execute,
            central_manager: Some("condor-main.lan".to_owned()),
        }
        .validate()
        .is_ok());
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::Execute,
            central_manager: Some("192.168.10.2".to_owned()),
        }
        .validate()
        .is_ok());
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::Execute,
            central_manager: Some("2001:db8::1".to_owned()),
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn rejects_msi_property_injection_and_invalid_addresses() {
        for address in [
            "",
            "host name",
            "host;RUNJOBS=Y",
            "\"host\"",
            "-bad.example",
            "bad..example",
        ] {
            assert!(
                ComputeSharingRequest {
                    role: ComputeNodeRole::Execute,
                    central_manager: Some(address.to_owned()),
                }
                .validate()
                .is_err(),
                "{address:?}"
            );
        }
        assert!(ComputeSharingRequest {
            role: ComputeNodeRole::CentralManager,
            central_manager: Some("other-host".to_owned()),
        }
        .validate()
        .is_err());
    }
}
