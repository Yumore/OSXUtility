use eframe::egui;

const HELP_TEXT: &str = include_str!("../../../../../configs/android-cleanad/help.md");
const PROMPT_TEXT: &str =
    include_str!("../../../../../configs/android-cleanad/prompts/android-settings-guide.zh-CN.md");
const ANDROID_ISSUE_TEMPLATE_URL: &str =
    "https://github.com/rddmwmddr/android-ad-cleaner/issues/new/choose";

pub(crate) struct AndroidHelpPanel;

impl AndroidHelpPanel {
    pub(crate) fn show(ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_source("android_help_panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut in_code_block = false;
                for line in HELP_TEXT.lines() {
                    let line = line.trim_end();
                    if line.starts_with("```") {
                        in_code_block = !in_code_block;
                        continue;
                    }
                    if in_code_block {
                        ui.monospace(line);
                    } else if let Some(text) = line.strip_prefix("# ") {
                        ui.heading(strip_inline_markers(text));
                    } else if let Some(text) = line.strip_prefix("## ") {
                        ui.separator();
                        ui.strong(strip_inline_markers(text));
                    } else if let Some(text) = line.strip_prefix("- ") {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("•");
                            ui.label(strip_inline_markers(text));
                        });
                    } else if !line.is_empty() {
                        ui.label(strip_inline_markers(line));
                    }
                }

                ui.separator();
                Self::show_connection_guide(ui);

                ui.separator();
                Self::show_local_prompt(ui);

                ui.separator();
                Self::show_feedback_link(ui);
            });
    }

    fn show_connection_guide(ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("首次连接：开发者选项与 USB 调试")
            .id_source("android_first_connection_guide")
            .show(ui, |ui| {
                ui.label(
                    "以下是常见菜单路径示例；不同品牌、系统版本可能改名或移动入口。请在手机上手动操作，应用不会自动打开设置或替你确认授权。",
                );

                ui.strong("1. 在手机上启用开发者模式");
                ui.label("先到设置中的“关于手机/关于本机”或品牌对应的版本信息页，再连续点按版本项 7 次。系统要求时输入手机锁屏密码；看到已进入开发者模式提示后继续。");
                ui.label("常见入口：OPPO / 一加 / realme：设置 → 关于本机 → 版本信息，点“版本号”；小米 / Redmi：设置 → 我的设备 → 全部参数与信息，点“OS 版本”；vivo / iQOO：设置 → 系统管理与升级 → 版本信息，点“软件版本号”；荣耀 / 华为：设置 → 关于手机，点“版本号”。");

                ui.add_space(6.0);
                ui.strong("2. 找到开发者选项并开启 USB 调试");
                ui.label("回到设置，优先使用顶部搜索查找“开发者选项”。常见位置包括：OPPO / 一加 / realme 的“系统与更新”、小米 / Redmi 的“更多设置”、vivo / iQOO 的“系统管理与升级”、荣耀 / 华为的“系统和更新”。打开页面顶部的开发者选项总开关，再在“调试”区域开启“USB 调试”。");
                ui.label("部分小米 / Redmi 系统在需要电脑点击手机界面时还要求开启“USB 调试（安全设置）”；是否可用和所需条件随系统版本而异。只在确有需要且理解权限影响时开启。");

                ui.add_space(6.0);
                ui.strong("3. 用数据线连接并在手机上授权");
                ui.label("使用支持数据传输的数据线。手机通知栏出现 USB 用途时可选“传输文件”；如果弹出“允许 USB 调试吗？”，请先确认这是你信任的电脑，再在手机弹窗上点“允许”。“始终允许使用这台计算机”只适用于自己的可信电脑。授权弹窗必须由你在手机上确认。");

                ui.add_space(6.0);
                ui.strong("4. 回到 AntiDefender 检查连接");
                ui.label("进入“安卓清理”页，在“ADB 与设备”区域点击“重新检查”。如果有多台设备，请手动选择目标；未授权或不可用的设备不能执行清理与设置变更。若本机没有 ADB，按页面确认项安装固定版本的 Google 官方 Platform-Tools。");
                ui.label("若显示设备未授权，解锁手机并查看授权弹窗；没有弹窗时可拔插数据线，或在手机开发者选项中撤销 USB 调试授权后重新连接。不要接受陌生电脑的授权请求。");

                ui.add_space(6.0);
                ui.strong("使用后关闭调试");
                ui.label("结束操作后，建议在手机开发者选项中关闭 USB 调试和开发者选项。关闭它们不会撤销已完成的手机设置变更。");
            });
    }

    fn show_local_prompt(ui: &mut egui::Ui) {
        ui.heading("Android 设置人工指引模板");
        ui.label(
            "这是本地文本模板，不会读取手机、联网或自动发送。分享前请移除设备标识和其他个人信息。",
        );

        let Some(prompt) = extract_prompt_body(PROMPT_TEXT) else {
            ui.colored_label(egui::Color32::RED, "本地模板格式无法识别。");
            return;
        };

        egui::ScrollArea::vertical()
            .id_source("android_help_prompt")
            .max_height(220.0)
            .show(ui, |ui| {
                ui.monospace(prompt);
            });

        if ui.button("复制模板到剪贴板").clicked() {
            ui.output_mut(|output| output.copied_text = prompt.to_owned());
        }
        ui.small("只有点击复制后，模板才会写入本机剪贴板；应用不会将其发送到任何服务。");
    }

    fn show_feedback_link(ui: &mut egui::Ui) {
        ui.heading("反馈与问题报告");
        ui.label("仅提供 GitHub 问题模板入口；应用不会自动填入、复制或提交内容，也不会附加设备信息或日志。");
        ui.hyperlink_to(
            "打开 AndroidAdCleaner GitHub 问题模板",
            ANDROID_ISSUE_TEMPLATE_URL,
        );
    }
}

fn extract_prompt_body(markdown: &str) -> Option<&str> {
    const START: &str = "```text";
    const END: &str = "\n```";

    let start = markdown.find(START)? + START.len();
    let remaining = markdown[start..]
        .strip_prefix("\r\n")
        .or_else(|| markdown[start..].strip_prefix('\n'))?;
    let end = remaining.find(END)?;
    Some(
        remaining[..end]
            .strip_suffix('\r')
            .unwrap_or(&remaining[..end]),
    )
}

fn strip_inline_markers(text: &str) -> String {
    text.replace("**", "").replace('`', "")
}
