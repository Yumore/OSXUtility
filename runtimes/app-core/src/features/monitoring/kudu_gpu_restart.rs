use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGpuRestartDevice {
    pub name: String,
    pub instance_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGpuRestartResult {
    pub ok: bool,
    pub devices: Vec<KuduGpuRestartDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KuduGpuRestartError {
    UnsupportedPlatform,
    PermissionDenied,
    Failed(String),
}

pub trait KuduGpuRestartProvider: Send + Sync {
    fn check_access(&self) -> Result<(), KuduGpuRestartError>;
    fn restart_gpu_drivers(&self) -> Result<KuduGpuRestartResult, KuduGpuRestartError>;
}

/// Mirrors the upstream PowerShell JSON parser: malformed payloads and
/// objects without both string fields are omitted, while input order is kept.
pub fn parse_gpu_restart_payload(stdout: &str) -> Vec<KuduGpuRestartDevice> {
    let Ok(value) = serde_json::from_str::<Value>(stdout.trim()) else {
        return Vec::new();
    };
    let values = match value {
        Value::Array(values) => values,
        value => vec![value],
    };
    values
        .into_iter()
        .filter_map(|value| {
            let object = value.as_object()?;
            let name = object.get("Name")?.as_str()?;
            let instance_id = object.get("InstanceId")?.as_str()?;
            Some(KuduGpuRestartDevice {
                name: name.to_owned(),
                instance_id: instance_id.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{parse_gpu_restart_payload, KuduGpuRestartDevice, KuduGpuRestartResult};
    use serde_json::json;

    #[test]
    fn parses_a_single_device_and_serializes_the_upstream_camel_case_shape() {
        let devices =
            parse_gpu_restart_payload(r#"{"Name":"Basic Display","InstanceId":"ROOT\\DISPLAY"}"#);
        assert_eq!(
            devices,
            vec![KuduGpuRestartDevice {
                name: "Basic Display".to_owned(),
                instance_id: r"ROOT\DISPLAY".to_owned(),
            }]
        );
        let result = KuduGpuRestartResult {
            ok: true,
            devices,
            error: None,
        };
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            json!({
                "ok": true,
                "devices": [{ "name": "Basic Display", "instanceId": r"ROOT\DISPLAY" }]
            })
        );
    }

    #[test]
    fn parses_multiple_devices_without_reordering_and_omits_malformed_items() {
        assert_eq!(
            parse_gpu_restart_payload(
                r#"[{"Name":"Intel UHD","InstanceId":"PCI\\INTEL"},{"Name":"NVIDIA","InstanceId":"PCI\\NVIDIA"},{"Name":12,"InstanceId":"bad"},{"Name":"missing id"}]"#
            ),
            vec![
                KuduGpuRestartDevice {
                    name: "Intel UHD".to_owned(),
                    instance_id: r"PCI\INTEL".to_owned(),
                },
                KuduGpuRestartDevice {
                    name: "NVIDIA".to_owned(),
                    instance_id: r"PCI\NVIDIA".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn blank_and_invalid_json_payloads_match_the_upstream_empty_fallback() {
        assert!(parse_gpu_restart_payload("").is_empty());
        assert!(parse_gpu_restart_payload("not-json").is_empty());
        assert!(parse_gpu_restart_payload("null").is_empty());
    }
}
