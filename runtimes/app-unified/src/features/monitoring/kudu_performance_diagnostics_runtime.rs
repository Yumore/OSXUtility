use app_integration::{
    DiagnosticSessionCipher, DiagnosticSessionStore, KuduCloudCredentials,
    KuduSettingsProvider as DiagnosticSettingsProvider, PerformanceDiagnosticsService,
};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) struct KuduPerformanceDiagnosticsRuntime {
    pub(crate) store: Arc<DiagnosticSessionStore>,
    pub(crate) service: Arc<PerformanceDiagnosticsService>,
}

impl KuduPerformanceDiagnosticsRuntime {
    pub(crate) fn new(
        settings: Arc<dyn app_core::kudu_config::KuduSettingsProvider>,
    ) -> Result<Self, String> {
        let user_data = user_data_directory()?;
        let store_directory = user_data.join("performance-diagnostics");
        let cipher: Arc<dyn DiagnosticSessionCipher> = Arc::new(cipher());
        let store = Arc::new(DiagnosticSessionStore::new(store_directory, cipher));
        let settings = Arc::new(DiagnosticSettingsAdapter { settings });
        let cloud = Arc::new(
            crate::kudu_performance_diagnostics_cloud::KuduPerformanceDiagnosticsCloudTransport::new()?,
        );
        let service = Arc::new(PerformanceDiagnosticsService::new(
            Arc::clone(&store),
            settings,
            cloud,
        ));
        Ok(Self { store, service })
    }
}

struct DiagnosticSettingsAdapter {
    settings: Arc<dyn app_core::kudu_config::KuduSettingsProvider>,
}

impl DiagnosticSettingsProvider for DiagnosticSettingsAdapter {
    fn cloud_credentials(&self) -> Result<Option<KuduCloudCredentials>, String> {
        let mut credentials = self.settings.read_cloud_credentials()?;
        if let Some(error) = credentials.api_key_error.take() {
            return Err(error);
        }
        let Some(api_key) = credentials.api_key.take() else {
            return Ok(None);
        };
        KuduCloudCredentials::new(api_key, credentials.machine_id).map(Some)
    }
}

fn user_data_directory() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        return app_platform_windows::kudu_user_data_directory();
    }
    #[cfg(unix)]
    {
        return app_platform_posix::kudu_user_data_directory();
    }
    #[allow(unreachable_code)]
    Err("Kudu diagnostics are unsupported on this platform.".to_owned())
}

#[cfg(windows)]
fn cipher() -> crate::kudu_performance_diagnostics_cipher::PlatformDiagnosticCipher {
    crate::kudu_performance_diagnostics_cipher::PlatformDiagnosticCipher
}

#[cfg(unix)]
fn cipher() -> crate::kudu_performance_diagnostics_cipher::PlatformDiagnosticCipher {
    crate::kudu_performance_diagnostics_cipher::PlatformDiagnosticCipher::new()
}
