#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduRestorePointResult {
    pub success: bool,
    pub error: Option<String>,
}

pub trait KuduRestorePointProvider: Send + Sync {
    fn create_restore_point(&self, description: &str) -> KuduRestorePointResult;
}

pub fn validate_restore_point_description(description: &str) -> Result<(), String> {
    if description.trim().is_empty() {
        return Err("Restore point description is required.".to_owned());
    }
    if description.chars().any(char::is_control) {
        return Err("Restore point description contains control characters.".to_owned());
    }
    if description.encode_utf16().count() >= 256 {
        return Err("Restore point description exceeds the Windows API limit.".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_restore_point_description;

    #[test]
    fn description_validation_accepts_unicode_and_enforces_api_bounds() {
        assert!(validate_restore_point_description("Before cleanup — 维护点").is_ok());
        assert!(validate_restore_point_description(" ").is_err());
        assert!(validate_restore_point_description("line\nbreak").is_err());
        assert!(validate_restore_point_description(&"x".repeat(256)).is_err());
        assert!(validate_restore_point_description(&"界".repeat(255)).is_ok());
    }
}
