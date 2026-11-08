use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use app_core::android_adaptation::{
    AndroidExplorationReport, AndroidExplorationToggle, ANDROID_ADAPTATION_REPORT_SCHEMA_VERSION,
};
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

use crate::android_device_session::AndroidDeviceSession;

const MAX_REPORTED_TOGGLES: usize = 512;
static SNAPSHOT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidModelExplorer;

impl AndroidModelExplorer {
    /// Reads only the current accessibility hierarchy and returns switch state without UI text,
    /// resource IDs, package inventory, serials, or notification contents.
    pub fn explore(
        &self,
        session: &AndroidDeviceSession,
        device: &AndroidDeviceInfo,
        cancellation: &CancellationToken,
    ) -> Result<AndroidExplorationReport, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }
        if device.connection_state != AndroidConnectionState::Device
            || device.serial.is_empty()
            || session.serial() != device.serial
        {
            return Err(AppError::new(
                "Android 探路必须绑定当前明确选择且已连接的设备。",
            ));
        }
        let hierarchy = session.read_hierarchy()?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 机型探路已取消。"));
        }

        let mut toggles = Vec::new();
        for node in hierarchy.nodes.iter().filter(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && is_toggle_control(&node.class_name, &node.resource_id)
        }) {
            if toggles.len() >= MAX_REPORTED_TOGGLES {
                return Err(AppError::new(
                    "当前页面的开关数量超过探路报告限制；未生成不完整报告。",
                ));
            }
            toggles.push(AndroidExplorationToggle {
                target_id: format!("toggle-{:04}", toggles.len() + 1),
                checked: node.checked,
                enabled: node.enabled,
            });
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let sequence = SNAPSHOT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let report = AndroidExplorationReport {
            schema_version: ANDROID_ADAPTATION_REPORT_SCHEMA_VERSION,
            snapshot_id: format!("explore-{now}-{sequence}"),
            captured_at_unix_ms: now,
            brand: device.brand.clone(),
            model: device.model.clone(),
            android_release: device.android_release.clone(),
            build: device.build.clone(),
            vendor_os_version: device.vendor_os_version.clone(),
            screen_width: hierarchy.screen.width,
            screen_height: hierarchy.screen.height,
            toggles,
        };
        report
            .validate()
            .map_err(|_| AppError::new("Android 探路数据超出脱敏报告格式限制；未保存报告。"))?;
        Ok(report)
    }
}

fn is_toggle_control(class_name: &str, resource_id: &str) -> bool {
    let class_name = class_name.to_ascii_lowercase();
    let resource_id = resource_id.to_ascii_lowercase();
    ["switch", "checkbox", "compoundbutton"]
        .iter()
        .any(|marker| class_name.contains(marker) || resource_id.contains(marker))
}
