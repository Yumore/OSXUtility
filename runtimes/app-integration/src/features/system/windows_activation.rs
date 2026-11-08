use crate::{CommandSpec, ProcessResult, ProcessRunner};
use app_core::cancellation::CancellationToken;
use app_core::windows_activation::{
    WindowsActivationConfirmation, WindowsActivationProvider, WindowsActivationStatus,
};
use std::sync::Arc;

const MAX_ACTIVATION_STDOUT_BYTES: usize = 64 * 1024;
const MAX_ACTIVATION_STDERR_BYTES: usize = 32 * 1024;

#[derive(Clone)]
pub struct WindowsActivationService {
    provider: Arc<dyn WindowsActivationProvider>,
    process_runner: ProcessRunner,
}

impl WindowsActivationService {
    pub fn new(provider: Arc<dyn WindowsActivationProvider>) -> Self {
        Self {
            provider,
            process_runner: ProcessRunner,
        }
    }

    pub fn read_status(&self) -> Result<WindowsActivationStatus, String> {
        self.provider.read_status()
    }

    pub fn open_activation_settings(&self) -> Result<(), String> {
        self.provider.open_activation_settings()
    }

    pub fn attempt_installed_license_activation(
        &self,
        confirmation: WindowsActivationConfirmation,
        cancellation: &CancellationToken,
    ) -> Result<ProcessResult, String> {
        let command = self.provider.prepare_activation(confirmation)?;
        let result = self
            .process_runner
            .run_with_output_limits_redacted(
                &CommandSpec {
                    executable: command.executable,
                    arguments: command.arguments,
                    working_directory: None,
                    timeout: command.timeout,
                    expected_sha256: None,
                },
                cancellation,
                MAX_ACTIVATION_STDOUT_BYTES,
                MAX_ACTIVATION_STDERR_BYTES,
            )
            .map_err(|error| error.to_string())?;
        Ok(ProcessResult {
            stdout: redact_key_related_output(&result.stdout),
            stderr: redact_key_related_output(&result.stderr),
            ..result
        })
    }
}

fn redact_key_related_output(output: &str) -> String {
    output
        .lines()
        .map(|line| {
            let normalized = line.to_ascii_lowercase();
            if normalized.contains("product key")
                || normalized.contains("productkey")
                || normalized.contains("partial key")
                || normalized.contains("partialkey")
                || line.contains("产品密钥")
                || line.contains("部分密钥")
                || contains_product_key_shaped_token(line)
            {
                "[授权工具输出含密钥字段，已隐藏]".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_product_key_shaped_token(line: &str) -> bool {
    line.split(|character: char| !character.is_ascii_alphanumeric() && character != '-')
        .any(|token| {
            let groups = token.split('-').collect::<Vec<_>>();
            groups.len() == 5
                && groups.iter().all(|group| {
                    group.len() == 5 && group.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
        })
}

#[cfg(test)]
mod tests {
    use super::{contains_product_key_shaped_token, redact_key_related_output};

    #[test]
    fn detects_product_key_shaped_tokens_wrapped_in_punctuation() {
        for output in [
            "Output: (ABCDE-FGHIJ-KLMNO-PQRST-UVWXY).",
            "Output: \"ABCDE-FGHIJ-KLMNO-PQRST-UVWXY\"",
            "Output: [ABCDE-FGHIJ-KLMNO-PQRST-UVWXY];",
        ] {
            assert!(contains_product_key_shaped_token(output));
            assert_eq!(
                redact_key_related_output(output),
                "[授权工具输出含密钥字段，已隐藏]"
            );
        }
    }

    #[test]
    fn does_not_classify_partial_or_non_ascii_groups_as_product_keys() {
        assert!(!contains_product_key_shaped_token(
            "ABCDE-FGHIJ-KLMNO-PQRST"
        ));
        assert!(!contains_product_key_shaped_token(
            "ABCDE-FGHIJ-KLMNO-PQRST-中中文"
        ));
    }
}
