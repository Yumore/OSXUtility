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

    /// Taps an exact navigation entry after rechecking the page owner and unique visible title.
    /// Unlike the general tap API, this path never waits for or wakes a locked device and rejects
    /// switch-like controls and clickable containers that contain switches.
    pub(crate) fn tap_navigation_entry(
        &self,
        expected: &AndroidUiNode,
        page: &AndroidPageIdentityExpectation,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<(), AppError> {
        self.session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面导航已取消；未点击。"));
            }
            let page_check =
                super::android_page_identity::inspect_page_locked(session, page, cancellation)?;
            if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
                return Err(page_identity_error(page_check.observation.outcome));
            }
            let hierarchy = page_check.hierarchy;
            let mut matches = hierarchy
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, node)| same_target(node, expected));
            let (target_index, node) = matches
                .next()
                .ok_or_else(|| AppError::new("页面已变化，原导航目标不再存在；未点击。"))?;
            if matches.next().is_some() {
                return Err(AppError::new("页面中存在多个相同导航目标；未点击。"));
            }
            if node.package_name != page.owner_package()
                || !node.visible
                || !node.enabled
                || !node.clickable
                || node.checkable
                || !node.bounds.within(hierarchy.screen)
                || is_switch_control(node)
                || has_switch_ancestor(&hierarchy, target_index)
                || contains_switch_descendant(&hierarchy, target_index)
            {
                return Err(AppError::new(
                    "导航目标不是当前应用内唯一、可见且非开关的控件；未点击。",
                ));
            }
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面导航已取消；未点击。"));
            }
            let (x, y) = node.bounds.center();
            let output =
                session.run_shell_locked(&["input", "tap", &x.to_string(), &y.to_string()])?;
            ensure_action_succeeded(&output, "点击已核验的 Android 导航条目")
        })
    }

    /// Scrolls only a verified page owned by the expected app. It never waits for or wakes a
    /// locked device and only gestures inside a visible scrollable node from that app.
    pub(crate) fn scroll_read_only_page(
        &self,
        page: &AndroidPageIdentityExpectation,
        up: bool,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<bool, AppError> {
        self.session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面滚动已取消；未执行。"));
            }
            let page_check =
                super::android_page_identity::inspect_page_locked(session, page, cancellation)?;
            if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
                return Err(page_identity_error(page_check.observation.outcome));
            }
            let hierarchy = page_check.hierarchy;
            let Some(container) = hierarchy
                .nodes
                .iter()
                .filter(|node| {
                    node.package_name == page.owner_package()
                        && node.visible
                        && node.scrollable
                        && node.bounds.within(hierarchy.screen)
                })
                .max_by_key(|node| {
                    (node.bounds.right - node.bounds.left)
                        .saturating_mul(node.bounds.bottom - node.bounds.top)
                })
            else {
                return Ok(false);
            };
            let x = container.bounds.center().0;
            let height = container.bounds.bottom - container.bounds.top;
            if height < 120 {
                return Ok(false);
            }
            let mut from_y = container.bounds.top + height * 4 / 5;
            let mut to_y = container.bounds.top + height / 4;
            if up {
                std::mem::swap(&mut from_y, &mut to_y);
            }
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面滚动已取消；未执行。"));
            }
            let output = session.run_shell_locked(&[
                "input",
                "swipe",
                &x.to_string(),
                &from_y.to_string(),
                &x.to_string(),
                &to_y.to_string(),
                "450",
            ])?;
            ensure_action_succeeded(&output, "在已核验的 Android 滚动区域内翻页")?;
            Ok(true)
        })
    }

    /// Sends Back only while the exact expected page identity is still visible.
    pub(crate) fn back_read_only_page(
        &self,
        page: &AndroidPageIdentityExpectation,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<(), AppError> {
        self.session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面返回已取消；未执行。"));
            }
            let page_check =
                super::android_page_identity::inspect_page_locked(session, page, cancellation)?;
            if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
                return Err(page_identity_error(page_check.observation.outcome));
            }
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 页面返回已取消；未执行。"));
            }
            let output = session.run_shell_locked(&["input", "keyevent", "4"])?;
            ensure_action_succeeded(&output, "从已核验的 Android 页面返回")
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

pub(crate) fn is_switch_control(node: &AndroidUiNode) -> bool {
    let class_name = node.class_name.to_ascii_lowercase();
    let resource_id = node.resource_id.to_ascii_lowercase();
    node.checkable
        || (class_name.contains("switch") && !class_name.contains("switcher"))
        || class_name.contains("checkbox")
        || class_name.contains("togglebutton")
        || class_name.contains("compoundbutton")
        || (resource_id.contains("switch") && !resource_id.contains("switcher"))
}

pub(crate) fn contains_switch_descendant(
    hierarchy: &super::android_ui_hierarchy::AndroidUiHierarchy,
    ancestor_index: usize,
) -> bool {
    hierarchy.nodes.iter().enumerate().any(|(index, node)| {
        if index == ancestor_index || !is_switch_control(node) {
            return false;
        }
        let mut parent_index = node.parent_index;
        while let Some(parent) = parent_index {
            if parent == ancestor_index {
                return true;
            }
            parent_index = hierarchy
                .nodes
                .get(parent)
                .and_then(|parent| parent.parent_index);
        }
        false
    })
}

fn has_switch_ancestor(
    hierarchy: &super::android_ui_hierarchy::AndroidUiHierarchy,
    target_index: usize,
) -> bool {
    let mut parent_index = hierarchy
        .nodes
        .get(target_index)
        .and_then(|node| node.parent_index);
    let mut depth = 0;
    while let Some(index) = parent_index {
        let Some(parent) = hierarchy.nodes.get(index) else {
            return true;
        };
        if is_switch_control(parent) {
            return true;
        }
        if depth >= 64 {
            return true;
        }
        parent_index = parent.parent_index;
        depth += 1;
    }
    false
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
