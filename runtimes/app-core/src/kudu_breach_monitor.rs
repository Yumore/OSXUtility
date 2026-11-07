use serde_json::Value;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduBreachMonitorSnapshot {
    pub emails: Vec<KuduMonitoredEmail>,
    pub limit: usize,
    pub usage: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduMonitoredEmail {
    pub email: String,
    pub last_checked_at: Option<String>,
    pub fresh: bool,
    pub monitoring_paused: bool,
    pub breaches: Vec<KuduBreachEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduBreachEntry {
    /// Upstream's `name` value is also the identifier accepted by acknowledge.
    pub name: String,
    pub title: String,
    pub domain: String,
    pub breach_date: String,
    pub data_classes: Vec<String>,
    pub pwn_count: u64,
    pub is_verified: bool,
    pub is_sensitive: bool,
    pub acknowledged_at: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduBreachAcknowledgeResult {
    pub status: String,
    pub acknowledged: usize,
}

pub trait KuduBreachMonitorProvider: Send + Sync {
    fn fetch(&self) -> Result<KuduBreachMonitorSnapshot, String>;
    fn add_emails(&self, emails: &[String]) -> Result<(), String>;
    fn remove_email(&self, email: &str) -> Result<(), String>;
    fn acknowledge(&self, breach_ids: &[String]) -> Result<KuduBreachAcknowledgeResult, String>;
}

/// Validates the upstream IPC email rule: one non-whitespace local/domain part and a dot in the
/// domain. The length limit matches JavaScript String.length (UTF-16 code units).
pub fn validate_breach_email(email: &str) -> Result<(), String> {
    if email.encode_utf16().count() > 254 || email.chars().any(char::is_whitespace) {
        return Err("邮箱地址无效或超过 254 个字符。".to_owned());
    }
    let Some((local, domain)) = email.split_once('@') else {
        return Err("邮箱地址无效。".to_owned());
    };
    if local.is_empty() || domain.contains('@') {
        return Err("邮箱地址无效。".to_owned());
    }
    let Some((domain_prefix, domain_suffix)) = domain.rsplit_once('.') else {
        return Err("邮箱地址无效。".to_owned());
    };
    if domain_prefix.is_empty() || domain_suffix.is_empty() {
        return Err("邮箱地址无效。".to_owned());
    }
    Ok(())
}

/// Applies the old IPC normalization only after the raw value has passed validation.
pub fn normalize_breach_email(email: &str) -> Result<String, String> {
    validate_breach_email(email)?;
    Ok(email.trim().to_lowercase())
}

pub fn validate_breach_email_batch(emails: &[String]) -> Result<Vec<String>, String> {
    if emails.is_empty() || emails.len() > 5 {
        return Err("一次只能添加 1 到 5 个邮箱。".to_owned());
    }
    emails
        .iter()
        .map(|email| normalize_breach_email(email))
        .collect()
}

pub fn validate_breach_ids(breach_ids: &[String]) -> Result<(), String> {
    if breach_ids.is_empty() || breach_ids.len() > 100 {
        return Err("一次只能确认 1 到 100 个泄露事件。".to_owned());
    }
    if breach_ids
        .iter()
        .any(|id| id.is_empty() || id.encode_utf16().count() > 200)
    {
        return Err("泄露事件标识无效。".to_owned());
    }
    Ok(())
}

pub fn parse_breach_monitor_response(raw: &Value) -> KuduBreachMonitorSnapshot {
    let raw_emails = raw
        .get("emails")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let emails = raw_emails
        .iter()
        .filter_map(parse_monitored_email)
        .collect::<Vec<_>>();
    let limit = raw
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(usize::MAX as u64) as usize;
    let usage = raw
        .get("usage")
        .and_then(Value::as_u64)
        .map(|value| value.min(usize::MAX as u64) as usize)
        .unwrap_or(emails.len());
    KuduBreachMonitorSnapshot {
        emails,
        limit,
        usage,
    }
}

fn parse_monitored_email(value: &Value) -> Option<KuduMonitoredEmail> {
    let object = value.as_object()?;
    let email = object.get("email")?.as_str()?;
    let raw_breaches = object
        .get("breaches")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let breaches = raw_breaches.iter().filter_map(parse_breach_entry).collect();
    Some(KuduMonitoredEmail {
        email: email.to_owned(),
        last_checked_at: object
            .get("last_checked_at")
            .and_then(Value::as_str)
            .map(str::to_owned),
        fresh: object
            .get("fresh")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        monitoring_paused: object
            .get("monitoring_paused")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        breaches,
    })
}

fn parse_breach_entry(value: &Value) -> Option<KuduBreachEntry> {
    let object = value.as_object()?;
    let name = object.get("name")?.as_str()?;
    let title = object.get("title").and_then(Value::as_str).unwrap_or(name);
    Some(KuduBreachEntry {
        name: name.to_owned(),
        title: title.to_owned(),
        domain: object
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        breach_date: object
            .get("breach_date")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        data_classes: object
            .get("data_classes")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        pwn_count: object.get("pwn_count").and_then(Value::as_u64).unwrap_or(0),
        is_verified: object
            .get("is_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_sensitive: object
            .get("is_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        acknowledged_at: object
            .get("acknowledged_at")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_breach_email, parse_breach_monitor_response, validate_breach_email_batch,
        validate_breach_ids, KuduBreachAcknowledgeResult, KuduBreachMonitorProvider,
        KuduBreachMonitorSnapshot,
    };
    use serde_json::json;
    use std::sync::Mutex;

    struct FixedMockProvider {
        snapshot: Mutex<KuduBreachMonitorSnapshot>,
    }

    impl KuduBreachMonitorProvider for FixedMockProvider {
        fn fetch(&self) -> Result<KuduBreachMonitorSnapshot, String> {
            Ok(self.snapshot.lock().unwrap().clone())
        }

        fn add_emails(&self, _emails: &[String]) -> Result<(), String> {
            Ok(())
        }

        fn remove_email(&self, _email: &str) -> Result<(), String> {
            Ok(())
        }

        fn acknowledge(
            &self,
            breach_ids: &[String],
        ) -> Result<KuduBreachAcknowledgeResult, String> {
            Ok(KuduBreachAcknowledgeResult {
                status: "ok".to_owned(),
                acknowledged: breach_ids.len(),
            })
        }
    }

    #[test]
    fn email_and_batch_validation_match_legacy_limits_without_echoing_values() {
        assert_eq!(
            normalize_breach_email("USER@example.test").unwrap(),
            "user@example.test"
        );
        assert!(normalize_breach_email(" user@example.test ").is_err());
        assert!(normalize_breach_email(&format!("{}@x.test", "a".repeat(250))).is_err());
        assert!(validate_breach_email_batch(&vec!["a@x.test".to_owned(); 5]).is_ok());
        assert!(validate_breach_email_batch(&vec!["a@x.test".to_owned(); 6]).is_err());
    }

    #[test]
    fn acknowledge_batch_validates_size_and_id_length_without_echoing_ids() {
        assert!(validate_breach_ids(&vec!["b1".to_owned(); 100]).is_ok());
        assert!(validate_breach_ids(&vec!["b1".to_owned(); 101]).is_err());
        assert!(validate_breach_ids(&["x".repeat(201)]).is_err());
        assert!(validate_breach_ids(&[String::new()]).is_err());
    }

    #[test]
    fn fixed_mock_fixture_parses_usage_sensitive_flags_and_ack_results_offline() {
        let fixture = json!({
            "limit": 3,
            "usage": 1,
            "emails": [{
                "email": "mock@example.test",
                "last_checked_at": "2026-10-20T00:00:00Z",
                "fresh": true,
                "monitoring_paused": false,
                "breaches": [{
                    "name": "mock-breach",
                    "title": "Mock title",
                    "domain": "mock.test",
                    "breach_date": "2026-01-01",
                    "data_classes": ["Email addresses", 5],
                    "pwn_count": 12,
                    "is_verified": true,
                    "is_sensitive": true,
                    "acknowledged_at": null
                }]
            }]
        });
        let snapshot = parse_breach_monitor_response(&fixture);
        assert_eq!(snapshot.limit, 3);
        assert_eq!(snapshot.usage, 1);
        assert_eq!(snapshot.emails[0].breaches[0].name, "mock-breach");
        assert!(snapshot.emails[0].breaches[0].is_sensitive);

        let provider = FixedMockProvider {
            snapshot: Mutex::new(snapshot),
        };
        assert_eq!(provider.fetch().unwrap().emails.len(), 1);
        assert_eq!(
            provider
                .acknowledge(&["mock-breach".into()])
                .unwrap()
                .acknowledged,
            1
        );
    }
}
