use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandSpec {
    pub executable: PathBuf,
    pub arguments: Vec<OsString>,
    pub working_directory: Option<PathBuf>,
    pub timeout: Duration,
    pub expected_sha256: Option<String>,
}

impl CommandSpec {
    pub fn validate(&self) -> Result<(), String> {
        if !self.executable.is_absolute() {
            return Err("外部程序必须使用显式绝对路径。".to_owned());
        }
        if self.timeout.is_zero() {
            return Err("外部程序超时时间必须大于零。".to_owned());
        }
        if let Some(directory) = &self.working_directory {
            if !directory.is_absolute() {
                return Err("工作目录必须使用显式绝对路径。".to_owned());
            }
        }
        if let Some(hash) = &self.expected_sha256 {
            if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("预期 SHA-256 必须是 64 位十六进制字符串。".to_owned());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::CommandSpec;
    use std::path::PathBuf;
    use std::time::Duration;

    fn spec() -> CommandSpec {
        CommandSpec {
            executable: PathBuf::from(r"C:\Windows\System32\where.exe"),
            arguments: Vec::new(),
            working_directory: None,
            timeout: Duration::from_secs(3),
            expected_sha256: None,
        }
    }

    #[test]
    fn requires_explicit_executable_path() {
        let mut command = spec();
        command.executable = PathBuf::from("where.exe");
        assert!(command.validate().is_err());
    }

    #[test]
    fn rejects_malformed_expected_hash() {
        let mut command = spec();
        command.expected_sha256 = Some("not-a-hash".to_owned());
        assert!(command.validate().is_err());
    }
}
