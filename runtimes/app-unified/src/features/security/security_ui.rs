use crate::machunt_audit;
use crate::{
    combined_scan_ui, community_signatures, defender_ui, definition_update_ui, engine_settings_ui,
    loading, material_card, memory_automation, platform, rootkit_ui, security, yara_ui, UnifiedApp,
};
use app_core::defender_status::DefenderStatus;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Clone, Copy)]
enum MachuntExportFormat {
    Text,
    Json,
    Html,
}

impl MachuntExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Json => "json",
            Self::Html => "html",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Text => "machunt_export_text",
            Self::Json => "machunt_export_json",
            Self::Html => "machunt_export_html",
        }
    }

    fn render(self, report: &machunt_audit::Report) -> Result<String, String> {
        match self {
            Self::Text => machunt_audit::export::text(report),
            Self::Json => machunt_audit::export::json(report),
            Self::Html => machunt_audit::export::html(report),
        }
    }
}

fn localized_launch_category(
    language: crate::language::Language,
    category: &str,
) -> Option<&'static str> {
    let key = match category {
        "service" => "beaglex_launch_category_service",
        "startup item" => "beaglex_launch_category_startup_item",
        "application" => "beaglex_launch_category_application",
        _ => return None,
    };
    Some(crate::language::text(language, key))
}

fn localized_machunt_note(language: crate::language::Language, note: &str) -> String {
    if note
        == "The Rust running-process query returned an error; available process rows were retained."
    {
        return crate::language::text(language, "machunt_running_processes_partial_query")
            .to_owned();
    }
    if let Some(count) = note
        .strip_prefix("The Rust LaunchAgent scan reported ")
        .and_then(|value| value.strip_suffix(" warning(s)."))
    {
        return crate::language::text(language, "machunt_launch_persistence_warnings")
            .replace("{count}", count);
    }
    if let Some(entry) = note.strip_prefix("TCC grant: ") {
        let fields = entry.split('\t').collect::<Vec<_>>();
        if let [scope, service, client, authorization] = fields.as_slice() {
            let scope = match *scope {
                "User" => crate::language::text(language, "machunt_tcc_scope_user"),
                "System" => crate::language::text(language, "machunt_tcc_scope_system"),
                _ => *scope,
            };
            return crate::language::text(language, "machunt_tcc_grant_entry")
                .replace("{scope}", scope)
                .replace("{service}", service)
                .replace("{client}", client)
                .replace("{authorization}", authorization);
        }
    }
    if let Some(gateway) = note.strip_prefix("Default gateway: ") {
        return crate::language::text(language, "machunt_network_gateway")
            .replace("{gateway}", gateway);
    }
    if let Some(ssid) = note.strip_prefix("Current Wi-Fi network (en0): ") {
        return crate::language::text(language, "machunt_network_wifi").replace("{ssid}", ssid);
    }
    if let Some(rows) = note.strip_prefix("ARP neighbors: ") {
        return crate::language::text(language, "machunt_network_arp").replace("{rows}", rows);
    }
    if let Some(addresses) = note.strip_prefix("Same MAC appears for multiple IPs: ") {
        return crate::language::text(language, "machunt_network_duplicate_mac")
            .replace("{addresses}", addresses);
    }
    if let Some(rows) = note.strip_prefix("Listening TCP sockets: ") {
        return crate::language::text(language, "machunt_network_listening")
            .replace("{rows}", rows);
    }
    if let Some(rows) = note.strip_prefix("Established TCP connections: ") {
        return crate::language::text(language, "machunt_network_established")
            .replace("{rows}", rows);
    }
    if let Some(servers) = note.strip_prefix("Configured DNS servers: ") {
        return crate::language::text(language, "machunt_dns_servers")
            .replace("{servers}", servers);
    }
    if let Some(settings) = note.strip_prefix("Network proxies: ") {
        return crate::language::text(language, "machunt_proxy_settings")
            .replace("{settings}", settings);
    }
    if let Some(paths) = note.strip_prefix("Recently modified sensitive files: ") {
        return crate::language::text(language, "machunt_recent_files").replace("{paths}", paths);
    }
    if let Some(items) = note.strip_prefix("Machunt baseline items removed since the last scan: ") {
        return crate::language::text(language, "machunt_baseline_removed")
            .replace("{items}", items);
    }

    for browser in ["Safari", "Chrome", "Brave", "Microsoft Edge"] {
        let prefix = format!("{browser} extension: ");
        if let Some(detail) = note.strip_prefix(&prefix) {
            return crate::language::text(language, "machunt_browser_extension_entry")
                .replace("{browser}", browser)
                .replace("{detail}", detail);
        }
    }

    let key = match note {
        "No default gateway was reported." => "machunt_network_gateway_none",
        "The default-gateway query was unavailable or incomplete." => {
            "machunt_network_gateway_incomplete"
        }
        "The default-gateway value reached a display limit." => "machunt_network_gateway_capped",
        "No Wi-Fi network name was reported for en0." => "machunt_network_wifi_none",
        "The Wi-Fi network query was unavailable or incomplete." => {
            "machunt_network_wifi_incomplete"
        }
        "The Wi-Fi network name reached a display limit." => "machunt_network_wifi_capped",
        "No ARP neighbors were reported." => "machunt_network_arp_none",
        "The ARP-neighbor query failed or was incomplete; results may be incomplete." => {
            "machunt_network_arp_incomplete"
        }
        "The ARP-neighbor inventory reached a display limit; results may be incomplete." => {
            "machunt_network_arp_capped"
        }
        "The duplicate-MAC list reached a display limit; results may be incomplete." => {
            "machunt_network_duplicate_mac_capped"
        }
        "No TCP listening sockets were reported." => "machunt_network_listening_none",
        "The TCP listening-socket query was unavailable or incomplete; results may be incomplete." => {
            "machunt_network_listening_incomplete"
        }
        "The TCP listening-socket inventory reached a display limit; results may be incomplete." => {
            "machunt_network_listening_capped"
        }
        "No established TCP connections were reported." => "machunt_network_established_none",
        "The established TCP-connection query was unavailable or incomplete; results may be incomplete." => {
            "machunt_network_established_incomplete"
        }
        "The established TCP-connection inventory reached a display limit; results may be incomplete." => {
            "machunt_network_established_capped"
        }
        "The network audit ran without administrator privileges; sockets owned by other users may not be visible." => {
            "machunt_network_visibility_limited"
        }
        "No DNS nameserver rows were reported." => "machunt_dns_none",
        "The DNS server query failed or was incomplete; results may be incomplete." => {
            "machunt_dns_incomplete"
        }
        "The DNS server inventory reached a display limit; results may be incomplete." => {
            "machunt_dns_capped"
        }
        "The DNS server query returned non-UTF-8 output; results may be incomplete." => {
            "machunt_dns_non_utf8"
        }
        "No network proxy rows were reported." => "machunt_proxy_none",
        "The network proxy query failed or was incomplete; results may be incomplete." => {
            "machunt_proxy_incomplete"
        }
        "The network proxy inventory reached a display limit; results may be incomplete." => {
            "machunt_proxy_capped"
        }
        "The network proxy query returned non-UTF-8 output; results may be incomplete." => {
            "machunt_proxy_non_utf8"
        }
        "The Rust hosts-file query could not open /etc/hosts; mappings could not be checked." => {
            "machunt_hosts_file_unavailable"
        }
        "The Rust hosts-file query could not read the complete file; mappings may be incomplete." => {
            "machunt_hosts_file_read_incomplete"
        }
        "The Rust hosts-file query reached its 1 MiB safety limit; mappings may be incomplete." => {
            "machunt_hosts_file_capped"
        }
        "The Rust hosts-file query returned non-UTF-8 data; mappings may be incomplete." => {
            "machunt_hosts_file_non_utf8"
        }
        "No recently modified files were reported in sensitive locations." => {
            "machunt_recent_files_none"
        }
        "The recent sensitive-file scan reached a safety limit; results may be incomplete." => {
            "machunt_recent_files_incomplete"
        }
        "Some sensitive locations or file metadata could not be inspected; results may be incomplete." => {
            "machunt_recent_files_metadata_incomplete"
        }
        "The current home directory is unavailable; user-scoped sensitive locations were skipped." => {
            "machunt_recent_files_home_unavailable"
        }
        "The recent sensitive-file list reached its display limit; more paths may exist." => {
            "machunt_recent_files_capped"
        }
        "The current home directory is unavailable; recent-download quarantine scanning was skipped." => {
            "machunt_quarantine_home_missing"
        }
        "No Downloads or Desktop directory was available for the recent-download scan." => {
            "machunt_quarantine_roots_missing"
        }
        "The Rust recent-download quarantine scan reached a safety limit; results may be incomplete." => {
            "machunt_quarantine_scan_limit"
        }
        "The recent-download quarantine findings reached the display limit; additional items are hidden." => {
            "machunt_quarantine_findings_capped"
        }
        "Some recent-download quarantine metadata could not be inspected safely." => {
            "machunt_quarantine_metadata_incomplete"
        }
        "The current home directory is unavailable; the persistence baseline was skipped." => {
            "machunt_baseline_home_missing"
        }
        "The current persistence or login-item inventory is incomplete; baseline comparison was skipped." => {
            "machunt_baseline_scan_incomplete"
        }
        "The Machunt persistence and login-item baseline was created for future comparisons." => {
            "machunt_baseline_created"
        }
        "The initial Machunt baseline could not be saved; use the action below to retry." => {
            "machunt_baseline_initial_save_failed"
        }
        "The saved Machunt baseline could not be read safely; use the action below to replace it." => {
            "machunt_baseline_unreadable"
        }
        "No new persistence or login items appeared since the Machunt baseline." => {
            "machunt_baseline_no_additions"
        }
        "The Machunt baseline removal list reached its display limit." => {
            "machunt_baseline_removed_capped"
        }
        "The Machunt baseline findings reached the display limit; additional new items are hidden." => {
            "machunt_baseline_findings_capped"
        }
        "The Rust LaunchAgent and LaunchDaemon scan could not complete." => {
            "machunt_launch_persistence_scan_failed"
        }
        "The Rust LaunchAgent inventory could not be fully inspected; some items may have been skipped." => {
            "machunt_launch_persistence_scan_incomplete"
        }
        "The Rust LaunchAgent signature scan reached its time limit; some items may not have been inspected." => {
            "machunt_launch_persistence_signature_limit"
        }
        "A LaunchAgent program path exceeded the command argument limit and was skipped." => {
            "machunt_launch_persistence_program_limit"
        }
        "A Developer ID notarization check could not complete." => {
            "machunt_launch_persistence_notarization_check"
        }
        "A code-signature check could not complete; that item was not classified." => {
            "machunt_launch_persistence_signature_check"
        }
        "Some LaunchAgent or LaunchDaemon items had no Program or ProgramArguments path; their signatures could not be checked." => {
            "machunt_launch_persistence_no_program"
        }
        "Developer ID launch items were found; confirm their publishers are known." => {
            "machunt_launch_persistence_developer_id"
        }
        "The Machunt LaunchAgent findings reached the display limit; additional items are hidden." => {
            "machunt_launch_persistence_findings_capped"
        }
        "The Rust running-process query could not complete; process status may be incomplete." => {
            "machunt_running_processes_query_failed"
        }
        "The Rust running-process query returned non-UTF-8 output; some process metadata may be unreadable." => {
            "machunt_running_processes_invalid_output"
        }
        "Some running-process rows could not be parsed; process coverage may be incomplete." => {
            "machunt_running_processes_unparsed_rows"
        }
        "The Rust running-process query reached its 1,000-process safety limit." => {
            "machunt_running_processes_process_limit"
        }
        "The Rust running-process signature scan reached its 45-second safety limit." => {
            "machunt_running_processes_time_limit"
        }
        "Some Rust code-signature queries could not complete within their safety limits; process status may be incomplete." => {
            "machunt_running_processes_signature_incomplete"
        }
        "Current persistence and login-item state was saved as the new Machunt baseline." => {
            "machunt_baseline_updated"
        }
        "The current persistence baseline could not be updated." => {
            "machunt_baseline_update_failed"
        }
        "No Safari extensions found." => "machunt_browser_extensions_empty",
        "The browser extension inventory reached its scan limit; results may be incomplete." => {
            "machunt_browser_extensions_limit"
        }
        "Some browser extension metadata could not be inspected safely; results may be incomplete." => {
            "machunt_browser_extensions_incomplete"
        }
        "The current home directory is unavailable; browser extension scanning was skipped." => {
            "machunt_browser_extensions_home_unavailable"
        }
        "The unified-log query is unavailable; deep results are incomplete." => {
            "machunt_deep_log_unavailable"
        }
        "The unified-log query reached its 30-second limit; deep results are incomplete." => {
            "machunt_deep_log_timeout"
        }
        "The unified-log output reached the 1 MiB limit; deep results are incomplete." => {
            "machunt_deep_log_output_capped"
        }
        "The unified-log query returned an error; deep results are incomplete." => {
            "machunt_deep_log_query_failed"
        }
        "Only the first 40 matching unified-log lines are shown." => {
            "machunt_deep_log_matches_capped"
        }
        "No obviously suspicious unified-log lines were found in the last 12 hours." => {
            "machunt_deep_log_no_matches"
        }
        "The TCC SQLite query is unavailable; grant coverage is incomplete." => {
            "machunt_tcc_query_unavailable"
        }
        "The TCC SQLite query could not run; grant coverage is incomplete." => {
            "machunt_tcc_query_could_not_run"
        }
        "User TCC database is unreadable; grant coverage is incomplete." => {
            "machunt_tcc_user_unreadable"
        }
        "System TCC database is unreadable; grant coverage is incomplete." => {
            "machunt_tcc_system_unreadable"
        }
        "User TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete." => {
            "machunt_tcc_user_sidecars_unavailable"
        }
        "System TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete." => {
            "machunt_tcc_system_sidecars_unavailable"
        }
        "The TCC SQLite query timed out; available grant rows are partial." => {
            "machunt_tcc_query_timeout"
        }
        "The TCC SQLite output reached its 512 KiB limit; available grant rows are partial." => {
            "machunt_tcc_output_capped"
        }
        "The TCC SQLite query returned an error; available grant rows are partial." => {
            "machunt_tcc_query_failed"
        }
        "Some TCC grant rows could not be decoded; results are incomplete." => {
            "machunt_tcc_malformed_rows"
        }
        "TCC grant results reached the 200-row display limit; more rows may exist." => {
            "machunt_tcc_rows_capped"
        }
        "A TCC grant identifier reached the display limit; results are incomplete." => {
            "machunt_tcc_identifier_capped"
        }
        "No authorized TCC grants were returned from the readable databases." => {
            "machunt_tcc_no_grants"
        }
        _ => return note.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn is_tcc_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The TCC SQLite query is unavailable; grant coverage is incomplete."
            | "The TCC SQLite query could not run; grant coverage is incomplete."
            | "User TCC database is unreadable; grant coverage is incomplete."
            | "System TCC database is unreadable; grant coverage is incomplete."
            | "User TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete."
            | "System TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete."
            | "The TCC SQLite query timed out; available grant rows are partial."
            | "The TCC SQLite output reached its 512 KiB limit; available grant rows are partial."
            | "The TCC SQLite query returned an error; available grant rows are partial."
            | "Some TCC grant rows could not be decoded; results are incomplete."
            | "TCC grant results reached the 200-row display limit; more rows may exist."
            | "A TCC grant identifier reached the display limit; results are incomplete."
    )
}

fn is_recent_quarantine_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The current home directory is unavailable; recent-download quarantine scanning was skipped."
            | "No Downloads or Desktop directory was available for the recent-download scan."
            | "The Rust recent-download quarantine scan reached a safety limit; results may be incomplete."
            | "The recent-download quarantine findings reached the display limit; additional items are hidden."
            | "Some recent-download quarantine metadata could not be inspected safely."
    )
}

fn is_baseline_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The current home directory is unavailable; the persistence baseline was skipped."
            | "The current persistence or login-item inventory is incomplete; baseline comparison was skipped."
            | "The initial Machunt baseline could not be saved; use the action below to retry."
            | "The saved Machunt baseline could not be read safely; use the action below to replace it."
            | "The current persistence baseline could not be updated."
            | "The Machunt baseline findings reached the display limit; additional new items are hidden."
    )
}

fn is_launch_persistence_incomplete_note(note: &str) -> bool {
    note.starts_with("The Rust LaunchAgent scan reported ") && note.ends_with(" warning(s).")
        || matches!(
            note,
            "The Rust LaunchAgent and LaunchDaemon scan could not complete."
                | "The Rust LaunchAgent inventory could not be fully inspected; some items may have been skipped."
                | "The Rust LaunchAgent signature scan reached its time limit; some items may not have been inspected."
                | "A LaunchAgent program path exceeded the command argument limit and was skipped."
                | "A Developer ID notarization check could not complete."
                | "A code-signature check could not complete; that item was not classified."
                | "Some LaunchAgent or LaunchDaemon items had no Program or ProgramArguments path; their signatures could not be checked."
                | "The Machunt LaunchAgent findings reached the display limit; additional items are hidden."
        )
}

fn is_running_processes_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The Rust running-process query could not complete; process status may be incomplete."
            | "The Rust running-process query returned an error; available process rows were retained."
            | "The Rust running-process query returned non-UTF-8 output; some process metadata may be unreadable."
            | "Some running-process rows could not be parsed; process coverage may be incomplete."
            | "The Rust running-process query reached its 1,000-process safety limit."
            | "The Rust running-process signature scan reached its 45-second safety limit."
            | "Some Rust code-signature queries could not complete within their safety limits; process status may be incomplete."
    )
}

fn is_browser_extensions_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The current home directory is unavailable; browser extension scanning was skipped."
            | "The browser extension inventory reached its scan limit; results may be incomplete."
            | "Some browser extension metadata could not be inspected safely; results may be incomplete."
    )
}

fn is_recent_files_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The recent sensitive-file scan reached a safety limit; results may be incomplete."
            | "Some sensitive locations or file metadata could not be inspected; results may be incomplete."
            | "The current home directory is unavailable; user-scoped sensitive locations were skipped."
            | "The recent sensitive-file list reached its display limit; more paths may exist."
    )
}

fn is_hosts_mappings_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The Rust hosts-file query could not open /etc/hosts; mappings could not be checked."
            | "The Rust hosts-file query could not read the complete file; mappings may be incomplete."
            | "The Rust hosts-file query reached its 1 MiB safety limit; mappings may be incomplete."
            | "The Rust hosts-file query returned non-UTF-8 data; mappings may be incomplete."
    )
}

fn is_network_settings_incomplete_note(note: &str) -> bool {
    matches!(
        note,
        "The DNS server query failed or was incomplete; results may be incomplete."
            | "The DNS server inventory reached a display limit; results may be incomplete."
            | "The DNS server query returned non-UTF-8 output; results may be incomplete."
            | "The network proxy query failed or was incomplete; results may be incomplete."
            | "The network proxy inventory reached a display limit; results may be incomplete."
            | "The network proxy query returned non-UTF-8 output; results may be incomplete."
    )
}

fn localized_machunt_category(language: crate::language::Language, category: &str) -> String {
    match category {
        "Download" => crate::language::text(language, "machunt_download_category").to_owned(),
        "Unified log" => crate::language::text(language, "machunt_deep_log_category").to_owned(),
        "Known IOC" => crate::language::text(language, "machunt_known_ioc_category").to_owned(),
        "Persistence baseline" => {
            crate::language::text(language, "machunt_baseline_category").to_owned()
        }
        _ => category.to_owned(),
    }
}

fn localized_machunt_title(language: crate::language::Language, title: &str) -> String {
    match title {
        "Recently downloaded executable" => {
            crate::language::text(language, "machunt_download_title").to_owned()
        }
        "Potentially suspicious recent log activity" => {
            crate::language::text(language, "machunt_deep_log_finding_title").to_owned()
        }
        "Known malware indicator path present" => {
            crate::language::text(language, "machunt_known_ioc_title").to_owned()
        }
        "Apple-named launch item targets a non-Apple-signed program" => {
            crate::language::text(language, "machunt_apple_masquerade_title").to_owned()
        }
        "New persistence or login item appeared since baseline" => {
            crate::language::text(language, "machunt_baseline_added_title").to_owned()
        }
        _ => title.to_owned(),
    }
}

fn localized_machunt_detail(language: crate::language::Language, detail: &str) -> String {
    if let Some(source) = detail.strip_prefix("Quarantine metadata source: ") {
        return crate::language::text(language, "machunt_download_source")
            .replace("{source}", source);
    }
    if let Some(item) = detail.strip_prefix("Machunt baseline item: ") {
        return crate::language::text(language, "machunt_baseline_added_detail")
            .replace("{item}", item);
    }
    if let Some(program) = detail.strip_prefix("Apple-masquerade target: ") {
        return crate::language::text(language, "machunt_apple_masquerade_detail")
            .replace("{program}", program);
    }
    match detail {
        "Presence of this path is a review signal, not proof of infection." => {
            crate::language::text(language, "machunt_known_ioc_detail").to_owned()
        }
        _ => detail.to_owned(),
    }
}

impl UnifiedApp {
    pub(super) fn show_security(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        #[cfg(target_os = "macos")]
        material_card(ui, self.theme, |ui| {
            self.macos_firewall_panel.show(ui, language)
        });
        if cfg!(windows) {
            #[cfg(windows)]
            {
                let cloud_context = ui.ctx().clone();
                self.windows_kudu_cloud_panel.show(
                    ui,
                    &cloud_context,
                    self.theme,
                    self.preferences.language,
                );
                let threat_context = ui.ctx().clone();
                material_card(ui, self.theme, |ui| {
                    self.windows_kudu_threat_monitor_panel.show(
                        ui,
                        &threat_context,
                        self.theme,
                        self.preferences.language,
                    );
                });
                let breach_context = ui.ctx().clone();
                material_card(ui, self.theme, |ui| {
                    self.windows_kudu_breach_monitor_panel.show(
                        ui,
                        &breach_context,
                        self.theme,
                        self.preferences.language,
                    );
                });
            }
            combined_scan_ui::show(self, ui);
            ui.separator();
            rootkit_ui::show(self, ui);
            ui.separator();
            engine_settings_ui::show(self, ui);
            ui.separator();
            self.show_defender_status(ui);
            ui.separator();
            defender_ui::show_operations(self, ui);
            ui.separator();
            yara_ui::show(self, ui);
            ui.separator();
            definition_update_ui::show(self, ui);
            ui.separator();
            let firewall_host_busy = self.security_operation_running();
            let language = self.preferences.language;
            if let Some(panel) = self.windows_firewall_audit_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "firewall_title"));
                    panel.show(ui, firewall_host_busy, language);
                });
            }
            let cve_host_busy = self.security_operation_running()
                && !self
                    .windows_cve_scanner_panel
                    .as_ref()
                    .is_some_and(crate::windows_cve_scanner::KuduCveScannerPanel::is_busy);
            let mut request_package_scan = false;
            if let Some(panel) = self.windows_cve_scanner_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "cve_title"));
                    panel.show(ui, self.theme, cve_host_busy, language);
                });
                request_package_scan = panel.take_package_scan_request();
            }
            if request_package_scan {
                self.page = crate::Page::Packages;
                self.confirm_windows_scan = true;
            }
            let app_privacy_host_busy = self.security_operation_running()
                && !self
                    .windows_app_privacy_panel
                    .as_ref()
                    .is_some_and(crate::windows_app_privacy_panel::WindowsAppPrivacyPanel::is_busy);
            if let Some(panel) = self.windows_app_privacy_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "app_privacy_title"));
                    panel.show(ui, self.theme, app_privacy_host_busy, language);
                });
            }
            let privacy_settings_host_busy = self.security_operation_running()
                && !self.windows_privacy_settings_panel.as_ref().is_some_and(
                    crate::windows_privacy_settings_panel::WindowsPrivacySettingsPanel::is_busy,
                );
            if let Some(panel) = self.windows_privacy_settings_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "privacy_title"));
                    panel.show(ui, self.theme, privacy_settings_host_busy, language);
                });
            }
        }
        if cfg!(target_os = "macos") {
            ui.heading(text("beaglex_composite_title"));
            ui.label(text("beaglex_composite_description"));
            let mut composite_schedule_changed = false;
            egui::ComboBox::from_id_salt("beaglex_composite_scan_schedule")
                .selected_text(security_scan_schedule_label(
                    self.automation.beaglex_scan_schedule,
                    language,
                ))
                .show_ui(ui, |ui| {
                    for schedule in [
                        memory_automation::SecurityScanSchedule::Off,
                        memory_automation::SecurityScanSchedule::Daily,
                        memory_automation::SecurityScanSchedule::Weekly,
                    ] {
                        composite_schedule_changed |= ui
                            .selectable_value(
                                &mut self.automation.beaglex_scan_schedule,
                                schedule,
                                security_scan_schedule_label(schedule, language),
                            )
                            .changed();
                    }
                });
            if composite_schedule_changed {
                self.persist_automation();
            }
            ui.small(text("beaglex_schedule_note"));
            if let Some(last) = self.automation.last_beaglex_scan_at_millis {
                ui.small(
                    text("beaglex_last_composite_scan")
                        .replace("{time}", &memory_automation::format_timestamp(last)),
                );
            }
            if ui
                .add_enabled(
                    self.pending_composite_security_scan.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && !self.defender_operations.is_running()
                        && !self.yara_operations.is_running()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_run_composite")),
                )
                .clicked()
            {
                self.start_composite_security_scan(false);
            }
            if self.pending_composite_security_scan.is_some() {
                loading(
                    ui,
                    if self.composite_security_scheduled {
                        text("beaglex_composite_scheduled_running")
                    } else {
                        text("beaglex_composite_running")
                    },
                );
            }
            if let Some(error) = &self.composite_security_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.composite_security_report {
                material_card(ui, self.theme, |ui| {
                    let mut summary = text("beaglex_composite_summary")
                        .replace("{sections}", &report.sections.len().to_string())
                        .replace("{findings}", &report.findings.len().to_string());
                    if report.truncated {
                        summary.push_str(text("beaglex_results_limited_suffix"));
                    }
                    ui.label(summary);
                    for section in &report.sections {
                        let color = match section.status {
                            "complete" => app_material::success(),
                            "partial" | "unavailable" | "skipped" => app_material::warning(),
                            _ => app_material::error(),
                        };
                        ui.colored_label(
                            color,
                            format!(
                                "{} · {}",
                                beaglex_section_name(section.name, language),
                                beaglex_section_status(section.status, language)
                            ),
                        );
                        ui.small(&section.detail);
                    }
                    if report.findings.is_empty()
                        && !report.truncated
                        && report
                            .sections
                            .iter()
                            .all(|section| section.status == "complete")
                    {
                        ui.colored_label(app_material::success(), text("beaglex_all_checks_clean"));
                    }
                    let displayed_findings = report.findings.iter().take(300);
                    if report.findings.is_empty() {
                        if report
                            .sections
                            .iter()
                            .all(|section| section.status == "complete")
                            && !report.truncated
                        {
                            ui.small(text("beaglex_no_findings_complete"));
                        } else {
                            ui.small(text("beaglex_no_findings_incomplete"));
                        }
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for finding in displayed_findings {
                                    let color = match finding.severity {
                                        "critical" => app_material::error(),
                                        "warning" => app_material::warning(),
                                        _ => app_material::text_secondary(),
                                    };
                                    let category =
                                        localized_launch_category(language, &finding.category)
                                            .unwrap_or(&finding.category);
                                    ui.colored_label(
                                        color,
                                        format!(
                                            "{} · {}",
                                            category,
                                            finding.message_key.map_or_else(
                                                || finding.title.clone(),
                                                |key| format!("{} · {}", finding.title, text(key)),
                                            )
                                        ),
                                    );
                                    if !finding.detail.is_empty() {
                                        ui.small(&finding.detail);
                                    }
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                        if report.findings.len() > 300 {
                            ui.small(
                                text("beaglex_findings_limit")
                                    .replace("{total}", &report.findings.len().to_string()),
                            );
                        }
                    }
                });
            }
            ui.add_space(16.0);
            ui.heading(text("beaglex_process_title"));
            ui.label(text("beaglex_process_description"));
            if ui
                .add_enabled(
                    self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_process_start")),
                )
                .clicked()
            {
                self.start_process_visibility_scan();
            }
            if self.pending_process_visibility_scan.is_some() {
                loading(ui, text("beaglex_process_loading"));
            }
            if let Some(error) = &self.process_visibility_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.process_visibility_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("beaglex_process_summary")
                            .replace("{ps}", &report.ps_process_count.to_string())
                            .replace("{libproc}", &report.libproc_process_count.to_string())
                            .replace("{findings}", &report.findings.len().to_string()),
                    );
                    if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::success(),
                            text("beaglex_process_no_differences"),
                        );
                    } else {
                        ui.colored_label(app_material::warning(), text("beaglex_process_review"));
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        text("beaglex_process_finding")
                                            .replace("{pid}", &finding.pid.to_string())
                                            .replace("{source}", &finding.source),
                                    );
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                    if report.truncated {
                        ui.colored_label(app_material::warning(), text("beaglex_process_limit"));
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading(text("beaglex_network_title"));
            ui.label(text("beaglex_network_description"));
            if ui
                .add_enabled(
                    self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_network_start")),
                )
                .clicked()
            {
                self.start_network_process_scan();
            }
            if self.pending_network_process_scan.is_some() {
                loading(ui, text("beaglex_network_loading"));
            }
            if let Some(error) = &self.network_process_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.network_process_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("beaglex_network_summary")
                            .replace("{processes}", &report.active_tcp_processes.to_string())
                            .replace("{signatures}", &report.signatures_checked.to_string())
                            .replace("{findings}", &report.findings.len().to_string()),
                    );
                    if report.skipped_processes > 0 {
                        ui.small(
                            text("beaglex_network_skipped")
                                .replace("{count}", &report.skipped_processes.to_string()),
                        );
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_network_limit_warning"),
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        ui.colored_label(
                            app_material::success(),
                            text("beaglex_network_no_findings"),
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_network_limited_no_findings"),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!("PID {} · {}", finding.pid, finding.detail),
                                    );
                                    ui.small(&finding.path);
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading(text("beaglex_permission_title"));
            ui.label(text("beaglex_permission_description"));
            ui.small(text("beaglex_permission_access_note"));
            if ui
                .add_enabled(
                    self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_permission_start")),
                )
                .clicked()
            {
                self.start_permission_audit();
            }
            if self.pending_permission_audit.is_some() {
                loading(ui, text("beaglex_permission_loading"));
            }
            if let Some(error) = &self.permission_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.permission_audit_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("beaglex_permission_summary")
                            .replace("{grants}", &report.permission_records.to_string())
                            .replace("{apps}", &report.applications_reviewed.to_string())
                            .replace("{findings}", &report.findings.len().to_string()),
                    );
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_permission_limit_warning"),
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        ui.colored_label(
                            app_material::success(),
                            text("beaglex_permission_no_findings"),
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_permission_limited_no_findings"),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    let color = if finding.application_path.is_some() {
                                        app_material::error()
                                    } else {
                                        app_material::warning()
                                    };
                                    ui.colored_label(
                                        color,
                                        format!(
                                            "{} · {}",
                                            finding.bundle_identifier,
                                            finding.services.join(", ")
                                        ),
                                    );
                                    ui.small(&finding.detail);
                                    if let Some(path) = &finding.application_path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading(text("beaglex_launch_title"));
            ui.label(text("beaglex_launch_description"));
            if ui
                .add_enabled(
                    self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_launch_start")),
                )
                .clicked()
            {
                self.start_launch_item_audit();
            }
            if self.pending_launch_item_audit.is_some() {
                loading(ui, text("beaglex_launch_loading"));
            }
            if let Some(error) = &self.launch_item_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.launch_item_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("beaglex_launch_summary")
                            .replace("{items}", &report.launch_items_reviewed.to_string())
                            .replace("{signatures}", &report.signatures_checked.to_string())
                            .replace("{findings}", &report.findings.len().to_string())
                            .replace("{skipped}", &report.skipped_items.to_string()),
                    );
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_launch_limit_warning"),
                        );
                    }
                    for warning in &report.warnings {
                        ui.small(warning);
                    }
                    if report.findings.is_empty()
                        && !report.truncated
                        && report.skipped_items == 0
                        && report.warnings.is_empty()
                    {
                        ui.colored_label(
                            app_material::success(),
                            text("beaglex_launch_no_findings"),
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_launch_limited_no_findings"),
                        );
                    }
                    if !report.findings.is_empty() {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    let category =
                                        localized_launch_category(language, finding.category)
                                            .unwrap_or(finding.category);
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!(
                                            "{} · {}",
                                            category,
                                            finding.message_key.map_or_else(
                                                || finding.title.clone(),
                                                |key| format!("{} · {}", finding.title, text(key)),
                                            )
                                        ),
                                    );
                                    if !finding.detail.is_empty() {
                                        ui.small(&finding.detail);
                                    }
                                    ui.small(&finding.launch_item_path);
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading(text("machunt_title"));
            ui.label(text("machunt_description"));
            ui.add_enabled_ui(self.pending_machunt_audit.is_none(), |ui| {
                ui.checkbox(
                    &mut self.machunt_deep_log_enabled,
                    text("machunt_deep_log_option"),
                );
            });
            ui.small(text("machunt_deep_log_privacy"));
            if ui
                .add_enabled(
                    self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("machunt_start")),
                )
                .clicked()
            {
                self.start_machunt_audit();
            }
            if self.pending_machunt_audit.is_some() {
                loading(ui, text("machunt_loading"));
            }
            if let Some(error) = &self.machunt_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            let mut accept_machunt_baseline_clicked = false;
            let mut machunt_export_request: Option<(MachuntExportFormat, PathBuf)> = None;
            if let Some(report) = &self.machunt_audit_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("machunt_summary")
                            .replace(
                                "{score}",
                                &report
                                    .score
                                    .map(|score| score.to_string())
                                    .unwrap_or_else(|| text("yara_unknown").to_owned()),
                            )
                            .replace(
                                "{grade}",
                                report.grade.as_deref().unwrap_or(text("yara_unknown")),
                            )
                            .replace("{findings}", &report.findings.len().to_string()),
                    );
                    let tcc_coverage_incomplete =
                        report.notes.iter().any(|note| is_tcc_incomplete_note(note));
                    #[cfg(target_os = "macos")]
                    let structured_coverage_incomplete = report
                        .check_statuses
                        .iter()
                        .any(|status| status.outcome == machunt_audit::CheckOutcome::Incomplete);
                    #[cfg(not(target_os = "macos"))]
                    let structured_coverage_incomplete = false;
                    #[cfg(target_os = "macos")]
                    {
                        for (check, clear_key, review_key, incomplete_key) in [
                            (
                                "Quarantined executables",
                                "machunt_quarantine_status_clear",
                                "machunt_quarantine_status_review",
                                "machunt_quarantine_status_incomplete",
                            ),
                            (
                                "Saved item comparison",
                                "machunt_baseline_status_clear",
                                "machunt_baseline_status_review",
                                "machunt_baseline_status_incomplete",
                            ),
                            (
                                "LaunchAgents and LaunchDaemons",
                                "machunt_launch_persistence_status_clear",
                                "machunt_launch_persistence_status_review",
                                "machunt_launch_persistence_status_incomplete",
                            ),
                            (
                                "Live process signatures",
                                "machunt_running_processes_status_clear",
                                "machunt_running_processes_status_review",
                                "machunt_running_processes_status_incomplete",
                            ),
                            (
                                "Installed browser extensions",
                                "machunt_browser_extensions_status_clear",
                                "machunt_browser_extensions_status_review",
                                "machunt_browser_extensions_status_incomplete",
                            ),
                            (
                                "Recently modified sensitive files",
                                "machunt_recent_files_status_clear",
                                "machunt_recent_files_status_review",
                                "machunt_recent_files_status_incomplete",
                            ),
                            (
                                "Hosts-file mappings",
                                "machunt_hosts_status_clear",
                                "machunt_hosts_status_review",
                                "machunt_hosts_status_incomplete",
                            ),
                            (
                                "Configured DNS servers",
                                "machunt_dns_status_clear",
                                "machunt_dns_status_review",
                                "machunt_dns_status_incomplete",
                            ),
                            (
                                "Network proxy settings",
                                "machunt_proxy_status_clear",
                                "machunt_proxy_status_review",
                                "machunt_proxy_status_incomplete",
                            ),
                        ] {
                            if let Some(status) = report
                                .check_statuses
                                .iter()
                                .find(|status| status.check == check)
                            {
                                let (key, color) = match status.outcome {
                                    machunt_audit::CheckOutcome::Clear => {
                                        (clear_key, app_material::success())
                                    }
                                    machunt_audit::CheckOutcome::Finding => {
                                        (review_key, app_material::warning())
                                    }
                                    machunt_audit::CheckOutcome::Incomplete => {
                                        (incomplete_key, app_material::warning())
                                    }
                                };
                                ui.colored_label(color, text(key));
                            }
                        }
                    }
                    let mut tcc_grant_notes = Vec::new();
                    for note in &report.notes {
                        if note.starts_with("TCC grant: ") {
                            tcc_grant_notes.push(note);
                        } else if is_tcc_incomplete_note(note)
                            || is_recent_quarantine_incomplete_note(note)
                            || is_baseline_incomplete_note(note)
                            || is_launch_persistence_incomplete_note(note)
                            || is_running_processes_incomplete_note(note)
                            || is_browser_extensions_incomplete_note(note)
                            || is_recent_files_incomplete_note(note)
                            || is_hosts_mappings_incomplete_note(note)
                            || is_network_settings_incomplete_note(note)
                        {
                            ui.colored_label(
                                app_material::warning(),
                                localized_machunt_note(language, note),
                            );
                        } else {
                            ui.small(localized_machunt_note(language, note));
                        }
                    }
                    if !tcc_grant_notes.is_empty() {
                        let heading = text("machunt_tcc_grants")
                            .replace("{count}", &tcc_grant_notes.len().to_string());
                        egui::CollapsingHeader::new(heading)
                            .default_open(true)
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(180.0)
                                    .show(ui, |ui| {
                                        for note in tcc_grant_notes {
                                            ui.small(localized_machunt_note(language, note));
                                        }
                                    });
                            });
                    }
                    if report.deep_log_incomplete {
                        ui.colored_label(
                            app_material::warning(),
                            text("machunt_deep_log_incomplete"),
                        );
                    }
                    if report.other_findings > 0 {
                        ui.small(
                            text("machunt_other_findings")
                                .replace("{count}", &report.other_findings.to_string()),
                        );
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            text("machunt_report_incomplete"),
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        if tcc_coverage_incomplete {
                            ui.colored_label(
                                app_material::warning(),
                                text("machunt_tcc_incomplete_no_findings"),
                            );
                        } else if structured_coverage_incomplete {
                            ui.colored_label(
                                app_material::warning(),
                                text("machunt_incomplete_no_findings"),
                            );
                        } else {
                            ui.colored_label(app_material::success(), text("machunt_no_findings"));
                        }
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            text("machunt_limited_no_findings"),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    let color = match finding.severity {
                                        "critical" => app_material::error(),
                                        "warning" => app_material::warning(),
                                        _ => app_material::text_secondary(),
                                    };
                                    ui.colored_label(
                                        color,
                                        format!(
                                            "{} · {}",
                                            localized_machunt_category(language, finding.category),
                                            localized_machunt_title(language, &finding.title)
                                        ),
                                    );
                                    ui.small(localized_machunt_detail(language, &finding.detail));
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                    ui.small(text("machunt_review_note"));
                    ui.small(text("machunt_export_privacy"));
                    ui.horizontal_wrapped(|ui| {
                        for format in [
                            MachuntExportFormat::Text,
                            MachuntExportFormat::Json,
                            MachuntExportFormat::Html,
                        ] {
                            if ui.button(text(format.label_key())).clicked() {
                                let filename = format!("machunt-report.{}", format.extension());
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter(text(format.label_key()), &[format.extension()])
                                    .set_file_name(filename)
                                    .save_file()
                                {
                                    machunt_export_request = Some((format, path));
                                }
                            }
                        }
                    });
                    if report.baseline_snapshot.is_some() {
                        ui.small(text("machunt_baseline_privacy"));
                        if ui.button(text("machunt_baseline_accept")).clicked() {
                            accept_machunt_baseline_clicked = true;
                        }
                    }
                });
            }
            if let Some((format, path)) = machunt_export_request {
                let succeeded = self
                    .machunt_audit_report
                    .as_ref()
                    .and_then(|report| format.render(report).ok())
                    .is_some_and(|contents| std::fs::write(path, contents).is_ok());
                self.machunt_export_succeeded = Some(succeeded);
            }
            if let Some(succeeded) = self.machunt_export_succeeded {
                ui.colored_label(
                    if succeeded {
                        app_material::success()
                    } else {
                        app_material::error()
                    },
                    text(if succeeded {
                        "machunt_export_succeeded"
                    } else {
                        "machunt_export_failed"
                    }),
                );
            }
            if accept_machunt_baseline_clicked {
                self.accept_machunt_baseline();
            }
            ui.add_space(12.0);
            ui.heading(text("beaglex_malware_path_title"));
            ui.label(text("beaglex_malware_path_description"));
            if ui
                .add_enabled(
                    self.pending_malware_marker_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("beaglex_malware_path_start")),
                )
                .clicked()
            {
                self.start_malware_marker_scan();
            }
            if self.pending_malware_marker_scan.is_some() {
                loading(ui, text("beaglex_malware_path_loading"));
            }
            if let Some(error) = &self.malware_marker_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.malware_marker_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("beaglex_malware_path_summary")
                            .replace("{entries}", &report.scanned_entries.to_string())
                            .replace("{matches}", &report.findings.len().to_string()),
                    );
                    if report.skipped_entries > 0 {
                        ui.small(
                            text("beaglex_malware_path_skipped")
                                .replace("{count}", &report.skipped_entries.to_string()),
                        );
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            text("beaglex_malware_path_limit_warning"),
                        );
                    }
                    if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::success(),
                            text("beaglex_malware_path_no_findings"),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        text("beaglex_malware_path_finding")
                                            .replace("{family}", &finding.family),
                                    );
                                    ui.small(finding.path.display().to_string());
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
        }
        ui.heading(text("clamav_security_title"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    platform::freshclam_executable().is_some()
                        && !self.windows_software_operations_busy()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("clamav_update_official_signatures")),
                )
                .clicked()
            {
                self.start_signature_update();
            }
            if platform::freshclam_executable().is_none() {
                ui.small(text("clamav_install_freshclam"));
            }
        });
        if self.pending_signature_update.is_some() {
            loading(ui, text("clamav_updating_signatures"));
        }
        if let Some(error) = &self.signature_update_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(report) = &self.signature_update {
            ui.colored_label(
                app_material::success(),
                text("clamav_official_signatures_available")
                    .replace("{path}", &report.database.display().to_string()),
            );
            if report.truncated {
                ui.colored_label(
                    app_material::warning(),
                    text("clamav_freshclam_output_truncated"),
                );
            }
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| ui.monospace(&report.output));
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_scheduled_scan_title"));
        ui.label(text("clamav_scheduled_scan_description"));
        let mut schedule_changed = false;
        egui::ComboBox::from_id_salt("security_scan_schedule")
            .selected_text(security_scan_schedule_label(
                self.automation.security_scan_schedule,
                language,
            ))
            .show_ui(ui, |ui| {
                for schedule in [
                    memory_automation::SecurityScanSchedule::Off,
                    memory_automation::SecurityScanSchedule::Daily,
                    memory_automation::SecurityScanSchedule::Weekly,
                ] {
                    schedule_changed |= ui
                        .selectable_value(
                            &mut self.automation.security_scan_schedule,
                            schedule,
                            security_scan_schedule_label(schedule, language),
                        )
                        .changed();
                }
            });
        if schedule_changed {
            self.persist_automation();
        }
        ui.horizontal(|ui| {
            ui.label(text("clamav_scheduled_target"));
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.automation.security_scan_target)
                    .hint_text(text("clamav_path_hint"))
                    .desired_width(360.0),
            );
            if response.changed() && response.lost_focus() {
                self.automation.normalise();
                self.persist_automation();
            }
        });
        if self.automation.security_scan_schedule != memory_automation::SecurityScanSchedule::Off
            && self.automation.security_scan_target.trim().is_empty()
        {
            ui.colored_label(
                app_material::warning(),
                text("clamav_scheduled_target_required"),
            );
        }
        if let Some(last) = self.automation.last_security_scan_at_millis {
            ui.small(
                text("clamav_last_scheduled_scan")
                    .replace("{time}", &memory_automation::format_timestamp(last)),
            );
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_community_signatures_title"));
        ui.label(text("clamav_community_signatures_description"));
        ui.hyperlink_to(
            text("clamav_twinclams_source"),
            "https://github.com/splunk/twinclams",
        );
        if let Some(database) = community_signatures::active_database_directory() {
            ui.small(
                text("clamav_active_community_database")
                    .replace("{path}", &database.display().to_string()),
            );
        } else {
            ui.small(text("clamav_no_community_database"));
        }
        if ui
            .add_enabled(
                platform::clamav_executable().is_some()
                    && platform::curl_executable().is_some()
                    && !self.windows_software_operations_busy()
                    && self.pending_malware_marker_scan.is_none()
                    && self.pending_process_visibility_scan.is_none()
                    && self.pending_network_process_scan.is_none()
                    && self.pending_permission_audit.is_none()
                    && self.pending_machunt_audit.is_none()
                    && self.pending_launch_item_audit.is_none()
                    && self.pending_composite_security_scan.is_none()
                    && self.pending_signature_update.is_none()
                    && self.pending_community_signature_update.is_none()
                    && self.pending_security_scan.is_none()
                    && self.pending_quarantine.is_none()
                    && self.confirm_quarantine.is_none(),
                egui::Button::new(text("clamav_update_twinclams")),
            )
            .clicked()
        {
            self.start_community_signature_update();
        }
        if platform::curl_executable().is_none() {
            ui.small(text("clamav_curl_unavailable"));
        } else if platform::clamav_executable().is_none() {
            ui.small(text("clamav_install_clamscan_community"));
        }
        if self.pending_community_signature_update.is_some() {
            loading(ui, text("clamav_downloading_twinclams"));
        }
        if let Some(report) = &self.community_signature_update {
            ui.colored_label(
                app_material::success(),
                text("clamav_twinclams_activated")
                    .replace("{files}", &report.files.to_string())
                    .replace("{bytes}", &report.total_bytes.to_string())
                    .replace("{path}", &report.database.display().to_string()),
            );
        }
        if let Some(error) = &self.community_signature_update_error {
            ui.colored_label(app_material::error(), error);
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_scan_target_title"));
        ui.label(text("clamav_scan_target_description"));
        material_card(ui, self.theme, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.scan_path).hint_text(text("clamav_path_hint")),
            );
            let ready = self.pending_security_scan.is_none()
                && !self.windows_software_operations_busy()
                && self.pending_malware_marker_scan.is_none()
                && self.pending_process_visibility_scan.is_none()
                && self.pending_network_process_scan.is_none()
                && self.pending_permission_audit.is_none()
                && self.pending_machunt_audit.is_none()
                && self.pending_launch_item_audit.is_none()
                && self.pending_composite_security_scan.is_none()
                && self.pending_signature_update.is_none()
                && self.pending_community_signature_update.is_none()
                && self.pending_quarantine.is_none()
                && self.confirm_quarantine.is_none()
                && platform::clamav_executable().is_some()
                && !self.scan_path.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new(text("clamav_scan_target")))
                .clicked()
            {
                self.start_security_scan(self.scan_path.clone(), false);
            }
        });
        if platform::clamav_executable().is_none() {
            ui.label(text("clamav_install_clamscan_scan"));
        } else {
            if let Some(database) = platform::clamav_database_directory() {
                ui.small(
                    text("clamav_official_signatures_path")
                        .replace("{path}", &database.display().to_string()),
                );
            }
            if let Some(database) = community_signatures::active_database_directory() {
                ui.small(
                    text("clamav_community_signatures_path")
                        .replace("{path}", &database.display().to_string()),
                );
            }
            if platform::clamav_database_directory().is_none()
                && community_signatures::active_database_directory().is_none()
            {
                ui.colored_label(
                    app_material::warning(),
                    text("clamav_no_signature_databases"),
                );
            }
        }
        if self.pending_security_scan.is_some() {
            loading(
                ui,
                if self.security_scan_scheduled {
                    text("clamav_running_scheduled_scan")
                } else {
                    text("clamav_scanning")
                },
            );
        }
        if self.pending_quarantine.is_some() {
            loading(ui, text("clamav_quarantine_loading"));
        }
        if let Some(error) = &self.scan_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.quarantine_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        if let Some(report) = &self.scan_report {
            let mut selected_candidate = None;
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                let color = if report.exit_code == Some(0)
                    && !report.timed_out
                    && !report.signatures_outdated
                {
                    app_material::success()
                } else if report.exit_code == Some(1) {
                    app_material::warning()
                } else {
                    app_material::error()
                };
                let status = if report.timed_out {
                    text("clamav_status_time_limit")
                } else if report.exit_code == Some(0) {
                    if report.signatures_outdated {
                        text("clamav_status_clean_outdated")
                    } else {
                        text("clamav_status_clean")
                    }
                } else if report.exit_code == Some(1) {
                    text("clamav_status_detections")
                } else {
                    text("clamav_status_incomplete")
                };
                ui.colored_label(color, status);
                ui.small(&report.target);
                ui.label(
                    text("clamav_scan_summary")
                        .replace("{scanned}", &report.summary.scanned_files.to_string())
                        .replace("{infected}", &report.summary.infected_files.to_string())
                        .replace(
                            "{directories}",
                            &report.summary.scanned_directories.to_string(),
                        ),
                );
                if report.truncated {
                    ui.colored_label(
                        app_material::warning(),
                        text("clamav_scan_output_truncated"),
                    );
                }
                if !report.summary.threats.is_empty() {
                    ui.separator();
                    ui.strong(text("clamav_detected_threats"));
                    for threat in report.summary.threats.iter().take(50) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(
                                app_material::error(),
                                format!("{}: {}", threat.path, threat.virus),
                            );
                            if let Some(candidate) =
                                report.quarantine_candidates.iter().find(|candidate| {
                                    candidate.reported_path == threat.path
                                        && candidate.virus == threat.virus
                                })
                            {
                                if ui
                                    .add_enabled(
                                        self.pending_quarantine.is_none(),
                                        egui::Button::new(text("clamav_move_to_trash")),
                                    )
                                    .clicked()
                                {
                                    selected_candidate = Some(candidate.clone());
                                }
                            } else {
                                ui.small(text("clamav_cannot_quarantine_safely"));
                            }
                        });
                    }
                    if report.summary.threats.len() > 50 {
                        ui.small(
                            text("clamav_threats_limit")
                                .replace("{total}", &report.summary.threats.len().to_string()),
                        );
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        ui.monospace(&report.output);
                    });
                if report.quarantine_unavailable_count > 0 {
                    ui.small(
                        text("clamav_quarantine_unavailable")
                            .replace("{count}", &report.quarantine_unavailable_count.to_string()),
                    );
                }
            });
            if let Some(candidate) = selected_candidate {
                self.confirm_quarantine = Some(candidate);
                self.quarantine_notice = None;
            }
        }
    }

    pub(super) fn show_quarantine_confirmation(&mut self, context: &egui::Context) {
        let Some(candidate) = self.confirm_quarantine.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("clamav_quarantine_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&candidate.virus);
                ui.monospace(&candidate.path);
                ui.label(text("clamav_quarantine_explanation"));
                ui.horizontal(|ui| {
                    cancel = ui.button(text("cancel")).clicked();
                    confirm = ui
                        .add_enabled(
                            self.pending_quarantine.is_none()
                                && !self.windows_software_operations_busy()
                                && self.pending_malware_marker_scan.is_none()
                                && self.pending_process_visibility_scan.is_none()
                                && self.pending_network_process_scan.is_none()
                                && self.pending_permission_audit.is_none()
                                && self.pending_machunt_audit.is_none()
                                && self.pending_launch_item_audit.is_none()
                                && self.pending_composite_security_scan.is_none()
                                && self.pending_security_scan.is_none()
                                && !self.defender_operations.is_running()
                                && !self.yara_operations.is_running()
                                && !self.definition_update_operations.is_running()
                                && self.pending_signature_update.is_none()
                                && self.pending_community_signature_update.is_none(),
                            // Do not launch a second ClamAV process if another operation
                            // became active while the confirmation window was open.
                            // The window is modal in normal use, but keep the action guarded.
                            egui::Button::new(text("clamav_move_to_trash_confirm")),
                        )
                        .clicked();
                });
            });
        if confirm {
            self.confirm_quarantine = None;
            let task_candidate = candidate.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(security::quarantine_to_trash(&task_candidate));
            });
            self.pending_quarantine = Some((candidate, receiver));
        } else if cancel || !open {
            self.confirm_quarantine = None;
        }
    }

    fn show_defender_status(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading("Microsoft Defender");
        if !self.defender_loaded {
            self.refresh_defender_status();
        }
        if ui
            .add_enabled(
                self.pending_defender_status.is_none(),
                egui::Button::new(text("defender_status_refresh")),
            )
            .clicked()
        {
            self.refresh_defender_status();
        }
        if self.pending_defender_status.is_some() {
            loading(ui, text("defender_status_loading"));
        }
        match &self.defender_status {
            Some(DefenderStatus::Available(status)) => {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("defender_status_service")
                            .replace("{status}", enabled(status.service_enabled, language)),
                    );
                    ui.label(
                        text("defender_status_antivirus")
                            .replace("{status}", enabled(status.antivirus_enabled, language)),
                    );
                    ui.label(text("defender_status_realtime").replace(
                        "{status}",
                        enabled(status.real_time_protection_enabled, language),
                    ));
                    ui.small(
                        text("defender_status_signature_version").replace(
                            "{version}",
                            status
                                .signature_version
                                .as_deref()
                                .unwrap_or(text("yara_unknown")),
                        ),
                    );
                    if let Some(days) = status.quick_scan_age_days {
                        ui.small(
                            text("defender_status_last_quick_scan")
                                .replace("{days}", &days.to_string()),
                        );
                    }
                    if let Some(days) = status.full_scan_age_days {
                        ui.small(
                            text("defender_status_last_full_scan")
                                .replace("{days}", &days.to_string()),
                        );
                    }
                });
            }
            Some(DefenderStatus::Unavailable { reason }) => {
                ui.colored_label(app_material::warning(), reason);
            }
            None => {}
        }
    }
}

fn beaglex_section_name(name: &str, language: crate::language::Language) -> String {
    let key = match name {
        "ClamAV" => "beaglex_section_clamav",
        "ClamAV files" => "beaglex_section_clamav",
        "Launch item signatures" => "beaglex_section_launch_items",
        "Network process signatures" => "beaglex_section_network_processes",
        "Sensitive permissions" => "beaglex_section_sensitive_permissions",
        "Known malware path markers" => "beaglex_section_malware_paths",
        "Process visibility cross-check" => "beaglex_section_process_visibility",
        "Hosts integrity" => "beaglex_section_hosts_integrity",
        "Machunt system audit" => "beaglex_section_machunt",
        _ => return name.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn beaglex_section_status(status: &str, language: crate::language::Language) -> String {
    let key = match status {
        "complete" => "beaglex_status_complete",
        "partial" => "beaglex_status_partial",
        "unavailable" => "beaglex_status_unavailable",
        "skipped" => "beaglex_status_skipped",
        "failed" => "beaglex_status_failed",
        _ => return status.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn security_scan_schedule_label(
    schedule: memory_automation::SecurityScanSchedule,
    language: crate::language::Language,
) -> &'static str {
    let key = match schedule.label() {
        "Off" => "clamav_schedule_off",
        "Daily" => "clamav_schedule_daily",
        "Weekly" => "clamav_schedule_weekly",
        label => return label,
    };
    crate::language::text(language, key)
}

fn enabled(value: bool, language: crate::language::Language) -> &'static str {
    if value {
        crate::language::text(language, "enabled")
    } else {
        crate::language::text(language, "disabled")
    }
}
