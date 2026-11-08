use crate::error::AppError;
use crate::platform::PlatformInfo;
use crate::result::OperationResult;
use crate::status::OperationStatus;

pub fn run_read_only_preflight(platform: &dyn PlatformInfo) -> Result<OperationResult, AppError> {
    let snapshot = platform
        .snapshot()
        .map_err(|error| error.at_stage("读取平台状态"))?;
    let support_status = if snapshot.supported {
        "当前平台受支持"
    } else {
        "当前平台尚未迁移"
    };
    let result = OperationResult::new(
        if snapshot.supported {
            OperationStatus::Success
        } else {
            OperationStatus::Skipped
        },
        format!("{}；{}。", snapshot.name, support_status),
    )
    .with_detail(if snapshot.elevated {
        "当前进程具有管理员权限。"
    } else {
        "当前进程不是管理员权限。"
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::run_read_only_preflight;
    use crate::error::AppError;
    use crate::platform::{PlatformInfo, PlatformSnapshot};
    use crate::status::OperationStatus;

    struct FakePlatform;

    impl PlatformInfo for FakePlatform {
        fn snapshot(&self) -> Result<PlatformSnapshot, AppError> {
            Ok(PlatformSnapshot {
                name: "测试平台".to_owned(),
                supported: true,
                elevated: false,
            })
        }
    }

    #[test]
    fn reports_read_only_platform_state() {
        let result = run_read_only_preflight(&FakePlatform).expect("preflight succeeds");
        assert_eq!(result.status, OperationStatus::Success);
        assert!(result.summary.contains("测试平台"));
        assert!(result.details[0].contains("不是管理员"));
    }
}
