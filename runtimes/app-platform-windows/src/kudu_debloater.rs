use app_core::cancellation::CancellationToken;
use app_core::kudu_debloater::{
    scan_installed_packages, KuduBloatwareCandidate, KuduBloatwareProgress,
    KuduBloatwareRemovalRequest, KuduDebloaterProvider,
};
use app_core::win11_debloat::Win11DebloatAppRemovalResult;

#[derive(Default)]
pub struct WindowsKuduDebloater;

impl KuduDebloaterProvider for WindowsKuduDebloater {
    fn scan(&self) -> Result<Vec<KuduBloatwareCandidate>, String> {
        let installed = crate::list_current_user_win11_debloat_appx_names()?;
        Ok(scan_installed_packages(&installed))
    }

    fn remove(
        &self,
        request: &KuduBloatwareRemovalRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduBloatwareProgress),
    ) -> Result<Vec<Win11DebloatAppRemovalResult>, String> {
        crate::remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
            &request.package_names,
            request.confirmed,
            &request.confirmation_phrase,
            request.remove_provisioned,
            &request.provisioned_confirmation_phrase,
            cancellation,
            progress,
        )
    }
}
