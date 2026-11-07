use app_platform_windows::{AndroidUsbDeviceHealth, WindowsAndroidUsbDevices};
use std::collections::BTreeMap;

pub fn handle(args: &[String]) -> Option<Result<(), (u8, String)>> {
    if !args
        .first()
        .is_some_and(|command| command.eq_ignore_ascii_case("android"))
        || !args
            .get(1)
            .is_some_and(|command| command.eq_ignore_ascii_case("usb"))
    {
        return None;
    }
    Some(run(&args[2..]))
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    match args {
        [] => {
            println!("{}", usage());
            Ok(())
        }
        [command] if command == "-h" || command == "--help" => {
            println!("{}", usage());
            Ok(())
        }
        [command] if command.eq_ignore_ascii_case("scan") => scan(),
        _ => Err((2, usage().to_owned())),
    }
}

fn scan() -> Result<(), (u8, String)> {
    let devices = WindowsAndroidUsbDevices
        .scan()
        .map_err(|_| (1, "扫描 Android USB 设备失败；错误详情已省略。".to_owned()))?;
    if devices.is_empty() {
        println!("未发现受支持厂商的 Android USB 接口。没有执行驱动安装或 ADB 命令。");
        return Ok(());
    }

    let mut vendors = BTreeMap::<String, (usize, usize, usize)>::new();
    for device in &devices {
        let counts = vendors.entry(device.vendor_name.clone()).or_default();
        counts.0 += 1;
        counts.1 += usize::from(device.adb_interface_present);
        counts.2 += usize::from(!matches!(&device.health, AndroidUsbDeviceHealth::Working));
    }

    println!("Android USB/PnP 只读检测：发现 {} 个接口。", devices.len());
    for (vendor, (interfaces, adb_interfaces, problem_interfaces)) in vendors {
        println!(
            "{vendor}：接口 {interfaces} 个，ADB 接口 {adb_interfaces} 个，状态异常或未知 {problem_interfaces} 个。"
        );
    }
    println!("本命令只扫描 Windows PnP 清单；未输出设备标识或原始数据，也未安装驱动、选择设备或运行 ADB 命令。");
    Ok(())
}

fn usage() -> &'static str {
    "用法：antidefender-cli android usb scan\n仅在 Windows 上只读扫描受支持厂商的 Android USB/PnP 接口；不输出设备标识，不安装驱动，不选择或操作 ADB 设备。"
}
