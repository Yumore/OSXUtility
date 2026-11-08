use app_core::cancellation::CancellationToken;
use app_core::windows_activation::WindowsActivationConfirmation;
use app_integration::WindowsActivationService;
use app_platform_windows::WindowsActivation;
use std::sync::Arc;

pub fn handle(args: &[String]) -> Option<Result<(), (u8, String)>> {
    let command = args.first()?;
    if !command.eq_ignore_ascii_case("activation") {
        return None;
    }
    Some(run(&args[1..]))
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let Some(action) = args.first() else {
        return Err((2, usage()));
    };
    let service = WindowsActivationService::new(Arc::new(WindowsActivation));
    if action.eq_ignore_ascii_case("status") {
        if args.len() != 1 {
            return Err((2, usage()));
        }
        let status = service
            .read_status()
            .map_err(|error| (1, format!("读取 Windows 授权状态失败：{error}")))?;
        println!("Windows 版本：{}", status.edition);
        println!("许可通道：{}", status.channel.label());
        if let Some(detail) = status.channel.detail() {
            println!("通道信息：{detail}");
        }
        println!("授权状态：{}", status.license_state.label());
        if let Some(reason) = status.license_status_reason_hex() {
            println!("状态原因码：{reason}");
        }
        println!(
            "当前存在可识别的已安装许可：{}",
            if status.has_installed_license {
                "是"
            } else {
                "否"
            }
        );
        if let Some(minutes) = status.grace_period_minutes.filter(|minutes| *minutes > 0) {
            println!("宽限时间：约 {} 分钟", minutes);
        }
        if let Some(message) = status.diagnostic_message {
            println!("诊断信息：{message}");
        }
        return Ok(());
    }
    if !action.eq_ignore_ascii_case("attempt") {
        return Err((2, usage()));
    }

    let mut confirmed = false;
    let mut organization_managed_confirmed = false;
    for argument in &args[1..] {
        if argument.eq_ignore_ascii_case("--confirm") {
            if confirmed {
                return Err((2, "--confirm 不能重复。".to_owned()));
            }
            confirmed = true;
        } else if argument.eq_ignore_ascii_case("--organization-managed-confirmed") {
            if organization_managed_confirmed {
                return Err((2, "组织管理确认参数不能重复。".to_owned()));
            }
            organization_managed_confirmed = true;
        } else {
            return Err((2, usage()));
        }
    }
    if !confirmed {
        return Err((2, "尝试激活需要显式传入 --confirm。".to_owned()));
    }
    let result = service
        .attempt_installed_license_activation(
            WindowsActivationConfirmation {
                confirmed,
                organization_managed_confirmed,
            },
            &CancellationToken::default(),
        )
        .map_err(|error| (2, format!("激活请求未执行：{error}")))?;
    println!(
        "激活命令结果：{}；退出码：{}；耗时：{} ms",
        if result.succeeded() {
            "成功"
        } else if result.cancelled {
            "已取消"
        } else if result.timed_out {
            "超时"
        } else {
            "失败"
        },
        result
            .exit_code
            .map_or_else(|| "无".to_owned(), |code| code.to_string()),
        result.elapsed.as_millis()
    );
    for output in [result.stdout.trim(), result.stderr.trim()] {
        if !output.is_empty() {
            println!("{output}");
        }
    }
    if result.succeeded() {
        Ok(())
    } else {
        Err((
            1,
            "Windows 未报告激活命令成功；请检查系统激活设置。".to_owned(),
        ))
    }
}

fn usage() -> String {
    "用法：antidefender-cli activation status | activation attempt --confirm [--organization-managed-confirmed]".to_owned()
}
