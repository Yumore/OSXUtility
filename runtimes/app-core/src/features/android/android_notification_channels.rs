use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt;

pub const ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION: &str =
    "我已核对手机和通知渠道预览，并确认关闭所选渠道。";
pub const ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION: &str =
    "我已核对手机和通知渠道预览，并确认启用所选渠道。";
pub const ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION: &str =
    "我已核对手机、来源备份和通知渠道预览，并确认恢复所选渠道状态。";

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelApplyResult {
    /// Backup IDs covering the operation's targets. Current batch execution creates one snapshot.
    pub backup_ids: Vec<String>,
    pub applied_count: usize,
    /// Present when a batch stopped after one or more completed channel transactions.
    pub stopped_reason: Option<String>,
}

impl fmt::Debug for AndroidNotificationChannelApplyResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelApplyResult")
            .field("backup_ids", &"<redacted>")
            .field("applied_count", &self.applied_count)
            .field(
                "stopped_reason",
                &self.stopped_reason.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

use crate::android_backup::android_device_identity_digest;

const MARKETING_TERMS: &[&str] = &[
    "营销",
    "活动",
    "推荐",
    "推广",
    "热点",
    "热门",
    "资讯",
    "新闻",
    "福利",
    "优惠",
    "特惠",
    "精选",
    "精彩",
    "运营",
    "運營",
    "促销",
    "红包",
    "直播",
    "种草",
    "内容",
    "头条",
    "猜你",
    "好物",
    "权益",
    "会员",
    "签到",
    "广告",
    "營銷",
    "活動",
    "推薦",
    "推廣",
    "熱點",
    "熱門",
    "資訊",
    "新聞",
    "優惠",
    "精選",
    "營運",
    "促銷",
    "紅包",
    "種草",
    "內容",
    "頭條",
    "權益",
    "會員",
    "簽到",
    "廣告",
    "recommend",
    "promo",
    "market",
    "deal",
    "news",
    "topstory",
    "upsell",
    "offer",
];

const SKIPPED_SERVICE_TERMS: &[&str] = &[
    "下载",
    "更新",
    "安装",
    "上传",
    "订单",
    "物流",
    "快递",
    "交易",
    "支付",
    "付款",
    "账号",
    "安全",
    "验证",
    "通话",
    "来电",
    "消息",
    "聊天",
    "私信",
    "评论",
    "互动",
    "提醒",
    "闹钟",
    "日程",
    "天气预警",
    "系统",
    "前台",
    "后台",
    "服务运行",
    "播放",
    "媒体",
    "热点和网络共享",
    "智能热点",
    "红包助手",
    "盗窃",
    "驾驶状态",
    "权限建议",
    "运营商",
    "警告",
    "告警",
    "实时活动",
    "赛事",
    "护眼",
    "上层显示",
    "提取",
    "传输",
    "已共享",
    "正在进行",
    "下載",
    "安裝",
    "上傳",
    "訂單",
    "快遞",
    "帳號",
    "驗證",
    "通話",
    "來電",
    "訊息",
    "評論",
    "互動",
    "鬧鐘",
    "天氣預警",
    "系統",
    "後台",
    "服務運行",
    "媒體",
    "熱點和網路共享",
    "熱點和網絡共享",
    "智慧熱點",
    "智能熱點",
    "紅包助手",
    "竊盜",
    "盜竊",
    "駕駛狀態",
    "權限建議",
    "電信業者",
    "營運商",
    "運營商",
    "即時活動",
    "實時活動",
    "賽事",
    "護眼",
    "上層顯示",
    "傳輸",
    "正在進行",
];

const SERVICE_DEFAULT_UNCHECKED_TERMS: &[&str] = &[
    "TETHERING",
    "热点",
    "ENVELOPE",
    "红包",
    "auto lock",
    "盗窃",
    "hotspot",
    "drive_mode",
    "驾驶",
    "securitypermission",
    "权限建议",
    "直播",
    "ig_live",
    "警告",
    "告警",
    "实时活动",
    "赛事",
    "护眼",
    "清理加速",
    "普通通知",
    "推送通知",
    "个性化提示",
    "熱點",
    "紅包",
    "竊盜",
    "盜竊",
    "駕駛",
    "權限建議",
    "即時活動",
    "實時活動",
    "賽事",
    "護眼",
    "個人化提示",
];

const AD_NETWORK_TERMS: &[&str] = &[
    "tencentadnet",
    "adroi",
    "pangle",
    "admob",
    "applovin",
    "unityads",
    "mintegral",
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidNotificationChannelJudgement {
    pub marketing_candidate: bool,
    pub scan_excluded: bool,
    pub default_unchecked: bool,
    pub protected: bool,
    pub vivo_marketing_id: bool,
    pub ad_network_id: bool,
    pub foreground_service: bool,
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelCandidate {
    pub package_name: String,
    pub channel_id: String,
    pub name: String,
    /// Current channel state. The same eligible candidate can be explicitly enabled or disabled.
    pub enabled: bool,
    /// Every discovered channel starts unchecked because the scanner intentionally omits app labels.
    pub default_selected: bool,
}

impl fmt::Debug for AndroidNotificationChannelCandidate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelCandidate")
            .field("package_name", &"<redacted>")
            .field("channel_id", &"<redacted>")
            .field("name", &"<redacted>")
            .field("enabled", &self.enabled)
            .field("default_selected", &self.default_selected)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidNotificationChannelSkipCounts {
    pub disabled: usize,
    pub deleted: usize,
    pub app_notifications_blocked: usize,
    pub not_marketing: usize,
    pub service_or_system: usize,
    pub protected: usize,
    pub system_locked: usize,
    pub foreground_service: usize,
    pub truncated_id: usize,
    pub unknown: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AndroidNotificationChannelScan {
    pub candidates: Vec<AndroidNotificationChannelCandidate>,
    pub skipped: AndroidNotificationChannelSkipCounts,
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelVerificationRequest {
    pub package_name: String,
    pub channel_id: String,
    /// User-provided list label used only for the existing protected-channel rule.
    pub label: String,
}

impl fmt::Debug for AndroidNotificationChannelVerificationRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelVerificationRequest")
            .field("package_name", &"<redacted>")
            .field("channel_id", &"<redacted>")
            .field("label", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidNotificationChannelObservedState {
    Enabled,
    Disabled,
    Deleted,
    AppNotificationsBlocked,
    NotFound,
    Unknown,
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelVerificationItem {
    pub package_name: String,
    pub channel_id: String,
    pub state: AndroidNotificationChannelObservedState,
    pub protected: bool,
}

impl fmt::Debug for AndroidNotificationChannelVerificationItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelVerificationItem")
            .field("package_name", &"<redacted>")
            .field("channel_id", &"<redacted>")
            .field("state", &self.state)
            .field("protected", &self.protected)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelVerification {
    pub items: Vec<AndroidNotificationChannelVerificationItem>,
    pub still_enabled_unprotected: usize,
    pub unknown_count: usize,
}

impl fmt::Debug for AndroidNotificationChannelVerification {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelVerification")
            .field("item_count", &self.items.len())
            .field("still_enabled_unprotected", &self.still_enabled_unprotected)
            .field("unknown_count", &self.unknown_count)
            .finish()
    }
}

/// Transient parsed metadata used only to verify explicitly requested channels.
/// The raw `dumpsys notification` text is never stored in this model.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelObservation {
    pub package_name: String,
    pub channel_id: String,
    pub name: String,
    pub importance: Option<i32>,
    pub deleted: bool,
    pub app_notifications_blocked: bool,
    pub system_locked: bool,
    pub foreground_service: bool,
}

impl fmt::Debug for AndroidNotificationChannelObservation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelObservation")
            .field("package_name", &"<redacted>")
            .field("channel_id", &"<redacted>")
            .field("name", &"<redacted>")
            .field("importance", &self.importance)
            .field("deleted", &self.deleted)
            .field("app_notifications_blocked", &self.app_notifications_blocked)
            .field("system_locked", &self.system_locked)
            .field("foreground_service", &self.foreground_service)
            .finish()
    }
}

/// Verifies explicit channel selections from transient parsed metadata only.
/// Missing items remain `Unknown` if the source dump contained parse failures.
pub fn verify_android_notification_channels(
    requested: &[AndroidNotificationChannelVerificationRequest],
    observations: &[AndroidNotificationChannelObservation],
    parse_incomplete: bool,
) -> Result<AndroidNotificationChannelVerification, String> {
    const MAX_VERIFICATION_REQUESTS: usize = 512;
    if requested.is_empty() || requested.len() > MAX_VERIFICATION_REQUESTS {
        return Err("通知渠道复核数量为空或超过 512 项限制。".to_owned());
    }

    let mut requested_keys = HashSet::with_capacity(requested.len());
    for request in requested {
        if !is_android_package_name(&request.package_name)
            || !is_safe_verification_channel_identifier(&request.channel_id)
            || request.label.len() > 1024
            || request.label.chars().any(char::is_control)
            || !requested_keys.insert((
                request.package_name.clone(),
                request.channel_id.trim().to_owned(),
            ))
        {
            return Err("通知渠道复核目标包含无效或重复的包名、渠道 ID 或说明。".to_owned());
        }
    }

    if observations.len() > 20_000 {
        return Err("通知渠道复核状态超过 20,000 项限制。".to_owned());
    }
    let mut observed_by_key = HashMap::with_capacity(observations.len());
    for observation in observations {
        if !is_android_package_name(&observation.package_name)
            || !is_safe_verification_channel_identifier(&observation.channel_id)
            || observation.name.len() > 1024
            || observation.name.chars().any(char::is_control)
        {
            return Err("通知渠道复核包含无效的设备状态记录。".to_owned());
        }
        let key = (
            observation.package_name.clone(),
            observation.channel_id.trim().to_owned(),
        );
        if observed_by_key.insert(key, observation).is_some() {
            return Err("通知渠道复核状态包含重复目标；结果无法确认。".to_owned());
        }
    }
    let mut still_enabled_unprotected = 0usize;
    let mut unknown_count = 0usize;
    let mut items = Vec::with_capacity(requested.len());

    for request in requested {
        let key = (
            request.package_name.clone(),
            request.channel_id.trim().to_owned(),
        );
        let observation = observed_by_key.get(&key).copied();
        let state = match observation {
            Some(observation) => match observation.importance {
                None => AndroidNotificationChannelObservedState::Unknown,
                Some(_) if observation.deleted => AndroidNotificationChannelObservedState::Deleted,
                Some(0) => AndroidNotificationChannelObservedState::Disabled,
                Some(_) if observation.app_notifications_blocked => {
                    AndroidNotificationChannelObservedState::AppNotificationsBlocked
                }
                Some(_) => AndroidNotificationChannelObservedState::Enabled,
            },
            None if parse_incomplete => AndroidNotificationChannelObservedState::Unknown,
            None => AndroidNotificationChannelObservedState::NotFound,
        };
        let protected = classify_android_notification_channel(
            &request.package_name,
            &request.channel_id,
            observation
                .map(|value| value.name.as_str())
                .unwrap_or_default(),
            Some(&request.label),
            false,
        )
        .protected;
        if state == AndroidNotificationChannelObservedState::Enabled && !protected {
            still_enabled_unprotected = still_enabled_unprotected.saturating_add(1);
        }
        if state == AndroidNotificationChannelObservedState::Unknown {
            unknown_count = unknown_count.saturating_add(1);
        }
        items.push(AndroidNotificationChannelVerificationItem {
            package_name: request.package_name.clone(),
            channel_id: request.channel_id.trim().to_owned(),
            state,
            protected,
        });
    }

    Ok(AndroidNotificationChannelVerification {
        items,
        still_enabled_unprotected,
        unknown_count,
    })
}

/// One exact, manually selected notification channel in a disable preview.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelChange {
    pub package_name: String,
    pub channel_id: String,
    pub name: String,
    pub expected_enabled: bool,
    pub desired_enabled: bool,
}

impl fmt::Debug for AndroidNotificationChannelChange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelChange")
            .field("package_name", &"<redacted>")
            .field("channel_id", &"<redacted>")
            .field("name", &"<redacted>")
            .field("expected_enabled", &self.expected_enabled)
            .field("desired_enabled", &self.desired_enabled)
            .finish()
    }
}

/// Device-bound operation preview. It records the exact expected and desired state; the
/// integration layer still requires an explicit confirmation and revalidates the live device,
/// settings page, unique switch, side effects and post-change state before writing.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidNotificationChannelPlan {
    device_identity_digest: String,
    fingerprint: String,
    changes: Vec<AndroidNotificationChannelChange>,
}

impl fmt::Debug for AndroidNotificationChannelPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidNotificationChannelPlan")
            .field("device_identity_digest", &"<redacted>")
            .field("fingerprint", &self.fingerprint)
            .field("change_count", &self.changes.len())
            .field("changes", &"<redacted>")
            .finish()
    }
}

impl AndroidNotificationChannelPlan {
    pub fn device_identity_digest(&self) -> &str {
        &self.device_identity_digest
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn changes(&self) -> &[AndroidNotificationChannelChange] {
        &self.changes
    }

    /// Creates an independently fingerprinted, device-bound plan for one member of a batch.
    /// The integration layer still rechecks the live state before each transaction.
    pub fn single_change(&self, index: usize) -> Option<Self> {
        let change = self.changes.get(index)?.clone();
        let changes = vec![change];
        Some(Self {
            device_identity_digest: self.device_identity_digest.clone(),
            fingerprint: notification_plan_fingerprint(&self.device_identity_digest, &changes),
            changes,
        })
    }

    pub fn is_preview_only(&self) -> bool {
        true
    }

    pub fn is_bound_to(&self, device_identity_digest: &str) -> bool {
        self.device_identity_digest == device_identity_digest
    }
}

/// Builds a disable-only preview from exact channels in the latest eligible, read-only scan.
/// This does not enable a channel or write to the phone.
pub fn plan_android_notification_channel_disable(
    scan: &AndroidNotificationChannelScan,
    selected: &[(String, String)],
    device_serial: &str,
) -> Result<AndroidNotificationChannelPlan, String> {
    if selected.is_empty() || selected.len() > MAX_NOTIFICATION_CHANNEL_SELECTIONS {
        return Err("通知渠道选择数量为空或超过 512 项限制。".to_owned());
    }
    let digest = android_device_identity_digest(device_serial)?;
    let mut candidates = scan
        .candidates
        .iter()
        .map(|candidate| {
            (
                (
                    candidate.package_name.clone(),
                    candidate.channel_id.trim().to_owned(),
                ),
                candidate,
            )
        })
        .collect::<std::collections::HashMap<_, _>>();
    let mut seen = HashSet::with_capacity(selected.len());
    let mut changes = Vec::with_capacity(selected.len());
    for (package_name, channel_id) in selected {
        if !is_android_package_name(package_name)
            || !is_safe_channel_identifier(channel_id)
            || !seen.insert((package_name.clone(), channel_id.trim().to_owned()))
        {
            return Err("通知渠道选择包含无效或重复的目标。".to_owned());
        }
        let Some(candidate) =
            candidates.remove(&(package_name.clone(), channel_id.trim().to_owned()))
        else {
            return Err("选择项不属于当前扫描中可操作的通知渠道；请重新扫描。".to_owned());
        };
        if candidate.default_selected || !candidate.enabled {
            return Err("通知渠道候选状态无效；未生成操作预览。".to_owned());
        }
        changes.push(AndroidNotificationChannelChange {
            package_name: candidate.package_name.clone(),
            channel_id: candidate.channel_id.clone(),
            name: candidate.name.clone(),
            expected_enabled: true,
            desired_enabled: false,
        });
    }
    changes.sort_by(|left, right| {
        left.package_name
            .cmp(&right.package_name)
            .then_with(|| left.channel_id.cmp(&right.channel_id))
    });
    let fingerprint = notification_plan_fingerprint(&digest, &changes);
    Ok(AndroidNotificationChannelPlan {
        device_identity_digest: digest,
        fingerprint,
        changes,
    })
}

/// Builds an explicit enable preview for manually selected, currently disabled channels.
/// Callers must provide fresh observations; execution still rechecks the device and backs up the
/// current disabled states before any change.
pub fn plan_android_notification_channel_enable(
    selected: &[(String, String)],
    observations: &[AndroidNotificationChannelObservation],
    device_serial: &str,
) -> Result<AndroidNotificationChannelPlan, String> {
    if selected.is_empty() || selected.len() > MAX_NOTIFICATION_CHANNEL_SELECTIONS {
        return Err("通知渠道启用目标为空或超过 512 项限制。".to_owned());
    }
    let digest = android_device_identity_digest(device_serial)?;
    let mut observed = HashMap::with_capacity(observations.len());
    for item in observations {
        let key = (item.package_name.clone(), item.channel_id.trim().to_owned());
        if observed.insert(key, item).is_some() {
            return Err("当前通知状态包含重复渠道；未生成启用预览。".to_owned());
        }
    }
    let mut seen = HashSet::with_capacity(selected.len());
    let mut changes = Vec::with_capacity(selected.len());
    for (package_name, channel_id) in selected {
        if !is_android_package_name(package_name)
            || package_name.trim() != package_name
            || !is_safe_channel_identifier(channel_id)
            || channel_id.trim() != channel_id
            || !seen.insert((package_name.clone(), channel_id.clone()))
        {
            return Err("通知渠道启用目标包含无效或重复的包名、渠道 ID。".to_owned());
        }
        let Some(item) = observed
            .get(&(package_name.clone(), channel_id.clone()))
            .copied()
        else {
            return Err("指定通知渠道未能在当前设备唯一找到；未生成启用预览。".to_owned());
        };
        if item.importance != Some(0)
            || item.deleted
            || item.app_notifications_blocked
            || item.system_locked
            || item.foreground_service
            || channel_id.ends_with("...")
            || channel_id.ends_with('…')
        {
            return Err("指定通知渠道当前状态或渠道标记不符合安全启用条件。".to_owned());
        }
        let judgement = classify_android_notification_channel(
            &item.package_name,
            &item.channel_id,
            &item.name,
            None,
            item.foreground_service,
        );
        if !judgement.marketing_candidate || judgement.scan_excluded || judgement.protected {
            return Err(
                "指定渠道不属于可启用营销候选或命中通知保护规则；未生成启用预览。".to_owned(),
            );
        }
        changes.push(AndroidNotificationChannelChange {
            package_name: item.package_name.clone(),
            channel_id: item.channel_id.clone(),
            name: item.name.clone(),
            expected_enabled: false,
            desired_enabled: true,
        });
    }
    changes.sort_by(|left, right| {
        left.package_name
            .cmp(&right.package_name)
            .then_with(|| left.channel_id.cmp(&right.channel_id))
    });
    let fingerprint = notification_plan_fingerprint(&digest, &changes);
    Ok(AndroidNotificationChannelPlan {
        device_identity_digest: digest,
        fingerprint,
        changes,
    })
}

/// Builds a device-bound restore preview for exact notification-channel records from a verified
/// local backup. The observations must be freshly read from the currently selected device.
pub fn plan_android_notification_channel_restore(
    selected: &[(String, String, bool)],
    observations: &[AndroidNotificationChannelObservation],
    device_serial: &str,
) -> Result<AndroidNotificationChannelPlan, String> {
    if selected.is_empty() || selected.len() > MAX_NOTIFICATION_CHANNEL_SELECTIONS {
        return Err("通知渠道恢复目标为空或超过 512 项限制。".to_owned());
    }
    let digest = android_device_identity_digest(device_serial)?;
    let mut observed = std::collections::HashMap::with_capacity(observations.len());
    for item in observations {
        let key = (
            item.package_name.to_ascii_lowercase(),
            item.channel_id.trim().to_ascii_lowercase(),
        );
        if observed.insert(key, item).is_some() {
            return Err("当前通知状态包含重复渠道；未生成恢复预览。".to_owned());
        }
    }
    let mut seen = HashSet::with_capacity(selected.len());
    let mut changes = Vec::with_capacity(selected.len());
    for (package_name, channel_id, desired_enabled) in selected {
        let key = (
            package_name.to_ascii_lowercase(),
            channel_id.trim().to_ascii_lowercase(),
        );
        if !is_android_package_name(package_name)
            || !is_safe_channel_identifier(channel_id)
            || !seen.insert(key.clone())
        {
            return Err("通知渠道恢复目标包含无效或重复的记录。".to_owned());
        }
        let Some(item) = observed.get(&key).copied() else {
            return Err("来源备份中的渠道未在当前设备找到；未生成恢复预览。".to_owned());
        };
        let Some(importance) = item.importance else {
            return Err("当前渠道状态未知；未生成恢复预览。".to_owned());
        };
        if item.deleted || item.app_notifications_blocked {
            return Err("当前渠道已删除或应用通知总开关关闭；未生成恢复预览。".to_owned());
        }
        let expected_enabled = importance != 0;
        if expected_enabled == *desired_enabled {
            continue;
        }
        let judgement = classify_android_notification_channel(
            &item.package_name,
            &item.channel_id,
            &item.name,
            None,
            false,
        );
        if judgement.protected {
            return Err("来源备份目标当前命中通知保护规则；未生成恢复预览。".to_owned());
        }
        changes.push(AndroidNotificationChannelChange {
            package_name: item.package_name.clone(),
            channel_id: item.channel_id.clone(),
            name: item.name.clone(),
            expected_enabled,
            desired_enabled: *desired_enabled,
        });
    }
    if changes.is_empty() {
        return Err("来源备份中的渠道均已处于目标状态；无需写入。".to_owned());
    }
    changes.sort_by(|left, right| {
        left.package_name
            .cmp(&right.package_name)
            .then_with(|| left.channel_id.cmp(&right.channel_id))
    });
    let fingerprint = notification_plan_fingerprint(&digest, &changes);
    Ok(AndroidNotificationChannelPlan {
        device_identity_digest: digest,
        fingerprint,
        changes,
    })
}

const MAX_NOTIFICATION_CHANNEL_SELECTIONS: usize = 512;

/// Applies the upstream channel keyword policy without using app labels or notification content.
/// An empty app label intentionally makes every discovered channel require an explicit user choice.
pub fn classify_android_notification_channel(
    package_name: &str,
    channel_id: &str,
    name: &str,
    app_label: Option<&str>,
    foreground_service: bool,
) -> AndroidNotificationChannelJudgement {
    let name = name.trim();
    let channel_id = channel_id.trim();
    let package_name = package_name.trim();
    let app_label = app_label.unwrap_or_default().trim();
    let haystack = format!("{name} {channel_id}").to_lowercase();
    let id_lower = channel_id.to_lowercase();
    let fields = [package_name, channel_id, name, app_label];
    let vivo_marketing_id = is_vivo_marketing_channel_id(channel_id);
    let ad_network_id = contains_any(&id_lower, AD_NETWORK_TERMS);
    let marketing_candidate = ad_network_id || contains_any(&haystack, MARKETING_TERMS);
    let normalized_name = name.to_lowercase();
    let scan_excluded = (contains_any(&normalized_name, SKIPPED_SERVICE_TERMS)
        || contains_payment_word(&normalized_name))
        && !vivo_marketing_id
        && !ad_network_id;
    let protected_text = normalize_channel_text(name, channel_id, app_label);
    let protected = contains_photo_spot_pattern(&protected_text);
    let default_unchecked = fields
        .iter()
        .any(|field| contains_any(&field.to_lowercase(), SERVICE_DEFAULT_UNCHECKED_TERMS))
        || (package_name.to_lowercase().ends_with("youtube")
            && channel_id == "2"
            && !name.is_empty())
        || name == "其他";

    AndroidNotificationChannelJudgement {
        marketing_candidate,
        scan_excluded,
        default_unchecked,
        protected,
        vivo_marketing_id,
        ad_network_id,
        foreground_service,
    }
}

pub fn is_vivo_marketing_channel_id(channel_id: &str) -> bool {
    matches!(
        channel_id.trim().to_ascii_lowercase().as_str(),
        "vpushchannel_0" | "vpushchannel_4" | "vpushchannel_6"
    )
}

fn contains_any(value: &str, terms: &[&str]) -> bool {
    terms
        .iter()
        .any(|term| value.contains(&term.to_lowercase()))
}

/// Matches the upstream `\bpayments?\b` service-name rule without treating
/// `payment` inside a different word (for example, `repayment`) as a match.
fn contains_payment_word(value: &str) -> bool {
    const TERM: &str = "payment";

    value.match_indices(TERM).any(|(start, _)| {
        let preceding_is_word = value[..start]
            .chars()
            .next_back()
            .is_some_and(is_word_character);
        if preceding_is_word {
            return false;
        }

        let mut end = start + TERM.len();
        if value[end..].starts_with('s') {
            end += 's'.len_utf8();
        }
        !value[end..].chars().next().is_some_and(is_word_character)
    })
}

fn is_word_character(character: char) -> bool {
    character == '_' || character.is_alphanumeric()
}

fn normalize_channel_text(name: &str, channel_id: &str, app_label: &str) -> String {
    name.chars()
        .chain(channel_id.chars())
        .chain(app_label.chars())
        .filter(|character| {
            !character.is_whitespace() && !matches!(character, '\u{200b}' | '\u{feff}')
        })
        .collect()
}

fn contains_photo_spot_pattern(value: &str) -> bool {
    let simplified = value.replace('機', "机").replace('薦', "荐");
    simplified.contains("找机位")
        || simplified.contains("机位推荐")
        || simplified.contains("推荐机位")
}

fn notification_plan_fingerprint(
    device_identity_digest: &str,
    changes: &[AndroidNotificationChannelChange],
) -> String {
    let mut digest = Sha256::new();
    digest.update(b"android-notification-channel-plan-v2\0");
    update_hash_field(&mut digest, device_identity_digest);
    for change in changes {
        update_hash_field(&mut digest, &change.package_name);
        update_hash_field(&mut digest, &change.channel_id);
        update_hash_field(&mut digest, &change.name);
        digest.update([u8::from(change.expected_enabled)]);
        digest.update([u8::from(change.desired_enabled)]);
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn update_hash_field(digest: &mut Sha256, value: &str) {
    digest.update((value.len() as u64).to_be_bytes());
    digest.update(value.as_bytes());
}

fn is_android_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn is_safe_channel_identifier(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 256
        && !value.chars().any(char::is_control)
        && !value.contains('/')
        && !value.contains('\\')
}

fn is_safe_verification_channel_identifier(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::{
        classify_android_notification_channel, plan_android_notification_channel_disable,
        plan_android_notification_channel_enable, AndroidNotificationChannelCandidate,
        AndroidNotificationChannelObservation, AndroidNotificationChannelScan,
    };

    fn observation() -> AndroidNotificationChannelObservation {
        AndroidNotificationChannelObservation {
            package_name: "com.example.app".to_owned(),
            channel_id: "offers".to_owned(),
            name: "优惠活动".to_owned(),
            importance: Some(0),
            deleted: false,
            app_notifications_blocked: false,
            system_locked: false,
            foreground_service: false,
        }
    }

    #[test]
    fn enable_plan_accepts_only_explicit_eligible_marketing_channels() {
        let accepted = observation();
        let selected = vec![(accepted.package_name.clone(), accepted.channel_id.clone())];
        let plan = plan_android_notification_channel_enable(
            &selected,
            std::slice::from_ref(&accepted),
            "emulator-5554",
        )
        .expect("eligible marketing channel should be accepted");
        assert_eq!(plan.changes().len(), 1);

        let mut rejected = Vec::new();
        let mut non_marketing = observation();
        non_marketing.channel_id = "general".to_owned();
        non_marketing.name = "一般通知".to_owned();
        rejected.push(non_marketing);
        let mut system_locked = observation();
        system_locked.system_locked = true;
        rejected.push(system_locked);
        let mut foreground_service = observation();
        foreground_service.foreground_service = true;
        rejected.push(foreground_service);
        let mut truncated = observation();
        truncated.channel_id = "offers...".to_owned();
        rejected.push(truncated);

        for item in rejected {
            let selected = vec![(item.package_name.clone(), item.channel_id.clone())];
            assert!(
                plan_android_notification_channel_enable(&selected, &[item], "emulator-5554",)
                    .is_err()
            );
        }
    }

    #[test]
    fn disable_plan_rejects_a_channel_that_is_already_disabled() {
        let candidate = AndroidNotificationChannelCandidate {
            package_name: "com.example.app".to_owned(),
            channel_id: "offers".to_owned(),
            name: "优惠活动".to_owned(),
            enabled: false,
            default_selected: false,
        };
        let scan = AndroidNotificationChannelScan {
            candidates: vec![candidate],
            skipped: Default::default(),
        };

        assert!(plan_android_notification_channel_disable(
            &scan,
            &[("com.example.app".to_owned(), "offers".to_owned())],
            "emulator-5554",
        )
        .is_err());
    }

    #[test]
    fn payment_service_filter_matches_complete_unicode_word_boundaries() {
        let cases = [
            ("payment offer", true),
            ("payments offer", true),
            ("repayment offer", false),
            ("paymentsomething offer", false),
            ("payment_offer", false),
            ("paymentOffer", false),
            ("payment2", false),
            ("2payment", false),
            ("épayment", false),
            ("payment中", false),
        ];

        for (name, expected_excluded) in cases {
            let judgement = classify_android_notification_channel(
                "com.example.app",
                "channel",
                name,
                None,
                false,
            );
            assert_eq!(
                judgement.scan_excluded, expected_excluded,
                "unexpected payment service classification for {name:?}"
            );
        }
    }
}
