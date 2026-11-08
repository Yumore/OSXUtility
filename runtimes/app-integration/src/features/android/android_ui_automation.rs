use crate::android_device_session::AndroidDeviceSession;
use crate::android_ui_hierarchy::{AndroidScreenSize, AndroidUiNode};
use app_core::android_page_identity::{AndroidPageIdentityExpectation, AndroidPageIdentityOutcome};
use app_core::error::AppError;
use std::fmt;
use std::time::Duration;

const MAX_SWIPE_DURATION: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone)]
pub struct AndroidUiAutomation {
    session: AndroidDeviceSession,
}

impl AndroidUiAutomation {
    pub fn new(session: AndroidDeviceSession) -> Self {
        Self { session }
    }

    /// Verifies the focused page owner and one exact visible title around the same hierarchy read
    /// used to resolve the target node, then taps while retaining the device session lock.
    pub fn tap(
        &self,
        expected: &AndroidUiNode,
        page: &AndroidPageIdentityExpectation,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<(), AppError> {
        self.session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面操作已取消；未点击。"));
            }
            session.wait_until_unlocked_locked()?;
            let page_check =
                super::android_page_identity::inspect_page_locked(session, page, cancellation)?;
            if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
                return Err(page_identity_error(page_check.observation.outcome));
            }
            let hierarchy = page_check.hierarchy;
            let mut matches = hierarchy
                .nodes
                .iter()
                .filter(|node| same_target(node, expected));
            let node = matches
                .next()
                .ok_or_else(|| AppError::new("页面已变化，原目标节点不再存在；未点击。"))?;
            if matches.next().is_some() {
                return Err(AppError::new("页面中存在多个相同目标节点；未点击。"));
            }
            if !node.visible
                || !node.enabled
                || !node.clickable
                || !node.bounds.within(hierarchy.screen)
            {
                return Err(AppError::new(
                    "目标节点不可见、不可用、不可点击或超出屏幕；未点击。",
                ));
            }
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面操作已取消；未点击。"));
            }
            let (x, y) = node.bounds.center();
            let output =
                session.run_shell_locked(&["input", "tap", &x.to_string(), &y.to_string()])?;
            ensure_action_succeeded(&output, "点击已核验页面中的 Android 节点")
        })
    }

    pub fn swipe(
        &self,
        from: AndroidPoint,
        to: AndroidPoint,
        duration: Duration,
    ) -> Result<(), AppError> {
        if duration.is_zero() || duration > MAX_SWIPE_DURATION {
            return Err(AppError::new("滑动时长必须在 1 毫秒到 10 秒之间。"));
        }
        self.session.with_exclusive(|session| {
            session.wait_until_unlocked_locked()?;
            let screen = session.read_screen_size_locked()?;
            if !point_within(from, screen) || !point_within(to, screen) {
                return Err(AppError::new("滑动坐标超出当前屏幕；未执行。"));
            }
            let duration_ms = duration.as_millis().clamp(1, 10_000).to_string();
            let from_x = from.x.to_string();
            let from_y = from.y.to_string();
            let to_x = to.x.to_string();
            let to_y = to.y.to_string();
            let output = session.run_shell_locked(&[
                "input",
                "swipe",
                &from_x,
                &from_y,
                &to_x,
                &to_y,
                &duration_ms,
            ])?;
            ensure_action_succeeded(&output, "滑动 Android 页面")
        })
    }
}

fn page_identity_error(outcome: AndroidPageIdentityOutcome) -> AppError {
    let message = match outcome {
        AndroidPageIdentityOutcome::Matched => "Android 页面身份匹配。",
        AndroidPageIdentityOutcome::WindowOwnerChanged => {
            "操作期间 Android 窗口归属发生变化；未点击。"
        }
        AndroidPageIdentityOutcome::WindowOwnerUnknown => "无法确认 Android 窗口归属；未点击。",
        AndroidPageIdentityOutcome::WindowOwnerMismatch => {
            "当前 Android 窗口归属与预期页面不匹配；未点击。"
        }
        AndroidPageIdentityOutcome::PageTitleNotFound => "当前页面未找到唯一的预期标题；未点击。",
        AndroidPageIdentityOutcome::PageTitleAmbiguous => "当前页面存在多个预期标题；未点击。",
    };
    AppError::new(message)
}

impl fmt::Debug for AndroidUiAutomation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiAutomation")
            .field("session", &"<redacted>")
            .finish()
    }
}

fn same_target(current: &AndroidUiNode, expected: &AndroidUiNode) -> bool {
    current.parent_index == expected.parent_index
        && current.text == expected.text
        && current.content_description == expected.content_description
        && current.package_name == expected.package_name
        && current.resource_id == expected.resource_id
        && current.class_name == expected.class_name
        && current.bounds == expected.bounds
        && current.checked == expected.checked
        && current.checked_known == expected.checked_known
        && current.checkable == expected.checkable
        && current.enabled == expected.enabled
        && current.visible == expected.visible
        && current.clickable == expected.clickable
        && current.scrollable == expected.scrollable
}

fn point_within(point: AndroidPoint, screen: AndroidScreenSize) -> bool {
    point.x >= 0 && point.y >= 0 && point.x < screen.width as i32 && point.y < screen.height as i32
}

#[cfg(test)]
mod tests {
    use super::same_target;
    use crate::android_ui_hierarchy::{AndroidUiBounds, AndroidUiNode};

    fn node(package_name: &str) -> AndroidUiNode {
        AndroidUiNode {
            parent_index: Some(0),
            text: "开关".to_owned(),
            content_description: String::new(),
            package_name: package_name.to_owned(),
            resource_id: "pkg:id/toggle".to_owned(),
            class_name: "android.widget.Switch".to_owned(),
            bounds: AndroidUiBounds {
                left: 10,
                top: 20,
                right: 110,
                bottom: 60,
            },
            checked: false,
            checked_known: true,
            checkable: true,
            enabled: true,
            visible: true,
            clickable: true,
            scrollable: false,
        }
    }

    #[test]
    fn same_target_requires_the_same_package() {
        let expected = node("com.example.settings");
        assert!(same_target(&node("com.example.settings"), &expected));
        assert!(!same_target(&node("com.example.overlay"), &expected));
    }
}

fn ensure_action_succeeded(
    output: &crate::android_adb::AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 页面操作已取消；未执行后续动作。").at_stage(stage));
    }
    if output.timed_out {
        return Err(AppError::new("Android 页面操作超时；未执行后续动作。").at_stage(stage));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 页面操作失败；未执行后续动作。").at_stage(stage));
    }
    Ok(())
}
