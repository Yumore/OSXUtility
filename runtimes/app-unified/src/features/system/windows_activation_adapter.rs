use crate::windows_activation_panel::WindowsActivationPanelService;
use crate::windows_activation_result::ActivationAttemptResult;
use app_core::cancellation::CancellationToken;
use app_core::windows_activation::WindowsActivationConfirmation;
use app_integration::WindowsActivationService;
use std::sync::Arc;

pub(crate) struct WindowsActivationPanelAdapter {
    service: WindowsActivationService,
}

impl WindowsActivationPanelAdapter {
    pub(crate) fn new() -> Self {
        Self {
            service: WindowsActivationService::new(Arc::new(
                app_platform_windows::WindowsActivation,
            )),
        }
    }
}

impl WindowsActivationPanelService for WindowsActivationPanelAdapter {
    fn read_status(&self) -> Result<app_core::windows_activation::WindowsActivationStatus, String> {
        self.service.read_status()
    }

    fn open_activation_settings(&self) -> Result<(), String> {
        self.service.open_activation_settings()
    }

    fn attempt_installed_license_activation(
        &self,
        confirmation: WindowsActivationConfirmation,
        cancellation: &CancellationToken,
    ) -> Result<ActivationAttemptResult, String> {
        self.service
            .attempt_installed_license_activation(confirmation, cancellation)
            .map(|result| ActivationAttemptResult {
                succeeded: result.succeeded(),
                cancelled: result.cancelled,
                timed_out: result.timed_out,
                exit_code: result.exit_code,
                elapsed_milliseconds: result.elapsed.as_millis(),
                output: [result.stdout.trim(), result.stderr.trim()]
                    .into_iter()
                    .filter(|output| !output.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n"),
            })
    }
}
