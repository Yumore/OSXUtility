use app_core::kudu_performance_monitor::{
    KuduGpuTemperature, KuduPerformanceDiskHealth, KuduPerformanceMonitorProvider,
    KuduPerformanceQuickStats, KuduPerformanceTemperatures,
};
use app_platform_windows::WindowsKuduPerformanceMonitor;
use eframe::egui;
use std::collections::VecDeque;
use std::sync::{mpsc::Receiver, Arc};
use std::time::{Duration, Instant};

enum ProviderError {
    Detail(String),
    WorkerStopped,
}

#[derive(Default)]
pub(super) struct WindowsKuduPerformancePanel {
    provider: Option<Arc<WindowsKuduPerformanceMonitor>>,
    temperatures: Option<Result<KuduPerformanceTemperatures, ProviderError>>,
    pending_temperatures: Option<Receiver<Result<KuduPerformanceTemperatures, String>>>,
    next_temperature_refresh: Option<Instant>,
    performance_history: VecDeque<KuduPerformanceQuickStats>,
    pending_performance_stats: Option<Receiver<Result<KuduPerformanceQuickStats, String>>>,
    next_performance_sample: Option<Instant>,
    performance_sample_error: Option<ProviderError>,
    high_cpu_alert_dismissed: bool,
    disk_health: Option<Result<Vec<KuduPerformanceDiskHealth>, ProviderError>>,
    pending_disk_health: Option<Receiver<Result<Vec<KuduPerformanceDiskHealth>, String>>>,
    disk_health_requested: bool,
}

impl WindowsKuduPerformancePanel {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: crate::ThemeMode,
        language: crate::language::Language,
    ) {
        self.poll(ui.ctx());
        let sustained_high_cpu =
            app_core::kudu_performance_monitor::has_sustained_high_cpu(&self.performance_history);
        if !sustained_high_cpu {
            self.high_cpu_alert_dismissed = false;
        }
        let mut refresh_disk_health = false;

        if sustained_high_cpu && !self.high_cpu_alert_dismissed {
            let mut dismiss_alert = false;
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, "windows_high_cpu_alert"),
                    );
                    dismiss_alert = ui
                        .button(crate::language::text(
                            language,
                            "windows_high_cpu_alert_dismiss",
                        ))
                        .clicked();
                });
            });
            if dismiss_alert {
                self.high_cpu_alert_dismissed = true;
            }
            ui.add_space(10.0);
        }

        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(crate::language::text(
                    language,
                    "windows_hardware_monitoring",
                ));
                if self.pending_temperatures.is_some() || self.pending_performance_stats.is_some() {
                    ui.spinner();
                }
            });
            ui.small(crate::language::text(
                language,
                "windows_hardware_monitoring_note",
            ));
            ui.separator();

            if self.pending_temperatures.is_some() && self.temperatures.is_none() {
                crate::loading(
                    ui,
                    crate::language::text(language, "sampling_system_metrics"),
                );
            }
            match &self.temperatures {
                Some(Ok(temperatures)) => show_temperatures(ui, language, temperatures),
                Some(Err(error)) => show_error(ui, language, "windows_temperature_error", error),
                None => {}
            }
            if let Some(error) = &self.performance_sample_error {
                show_error(ui, language, "windows_performance_stats_error", error);
            }
        });

        ui.add_space(10.0);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(crate::language::text(language, "windows_disk_health_title"));
                refresh_disk_health = ui
                    .add_enabled(
                        self.pending_disk_health.is_none(),
                        egui::Button::new(crate::language::text(language, "refresh_snapshot")),
                    )
                    .clicked();
                if self.pending_disk_health.is_some() {
                    ui.spinner();
                }
            });

            if self.pending_disk_health.is_some() && self.disk_health.is_none() {
                crate::loading(
                    ui,
                    crate::language::text(language, "sampling_system_metrics"),
                );
            }
            match &self.disk_health {
                Some(Ok(disks)) if disks.is_empty() => {
                    ui.label(crate::language::text(language, "windows_disk_health_empty"));
                }
                Some(Ok(disks)) => show_disk_health(ui, language, disks),
                Some(Err(error)) => show_error(ui, language, "windows_disk_health_error", error),
                None => {}
            }
        });

        if refresh_disk_health {
            self.start_disk_health();
        }
    }

    fn poll(&mut self, context: &egui::Context) {
        if !self.disk_health_requested {
            self.start_disk_health();
        }

        let now = Instant::now();
        match self
            .pending_performance_stats
            .as_ref()
            .map(|receiver| receiver.try_recv())
        {
            Some(Ok(Ok(stats))) => {
                self.pending_performance_stats = None;
                self.performance_sample_error = None;
                self.performance_history.push_back(stats);
                while self.performance_history.len() > 5 {
                    self.performance_history.pop_front();
                }
                self.next_performance_sample = Some(now + Duration::from_secs(1));
            }
            Some(Ok(Err(error))) => {
                self.pending_performance_stats = None;
                self.performance_sample_error = Some(ProviderError::Detail(error));
                self.next_performance_sample = Some(now + Duration::from_secs(2));
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.pending_performance_stats = None;
                self.performance_sample_error = Some(ProviderError::WorkerStopped);
                self.next_performance_sample = Some(now + Duration::from_secs(2));
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.pending_performance_stats.is_none()
            && self
                .next_performance_sample
                .is_none_or(|deadline| Instant::now() >= deadline)
        {
            self.start_performance_sample();
        }

        match self
            .pending_temperatures
            .as_ref()
            .map(|receiver| receiver.try_recv())
        {
            Some(Ok(result)) => {
                let succeeded = result.is_ok();
                self.temperatures = Some(result.map_err(ProviderError::Detail));
                self.pending_temperatures = None;
                self.next_temperature_refresh =
                    Some(now + Duration::from_secs(if succeeded { 5 } else { 15 }));
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.temperatures = Some(Err(ProviderError::WorkerStopped));
                self.pending_temperatures = None;
                self.next_temperature_refresh = Some(now + Duration::from_secs(15));
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.pending_temperatures.is_none()
            && self
                .next_temperature_refresh
                .is_none_or(|deadline| Instant::now() >= deadline)
        {
            self.start_temperature_read();
        }

        match self
            .pending_disk_health
            .as_ref()
            .map(|receiver| receiver.try_recv())
        {
            Some(Ok(result)) => {
                self.disk_health = Some(result.map_err(ProviderError::Detail));
                self.pending_disk_health = None;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.disk_health = Some(Err(ProviderError::WorkerStopped));
                self.pending_disk_health = None;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.pending_temperatures.is_some()
            || self.pending_performance_stats.is_some()
            || self.pending_disk_health.is_some()
        {
            context.request_repaint_after(Duration::from_millis(100));
        } else if let Some(deadline) = [self.next_temperature_refresh, self.next_performance_sample]
            .into_iter()
            .flatten()
            .min()
        {
            context.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }
    }

    fn start_performance_sample(&mut self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let provider = self.provider();
        std::thread::spawn(move || {
            let _ = sender.send(provider.quick_stats());
        });
        self.pending_performance_stats = Some(receiver);
    }

    fn start_temperature_read(&mut self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let provider = self.provider();
        std::thread::spawn(move || {
            let _ = sender.send(provider.temperatures());
        });
        self.pending_temperatures = Some(receiver);
    }

    fn start_disk_health(&mut self) {
        if self.pending_disk_health.is_some() {
            return;
        }
        self.disk_health_requested = true;
        let (sender, receiver) = std::sync::mpsc::channel();
        let provider = self.provider();
        std::thread::spawn(move || {
            let _ = sender.send(provider.disk_health());
        });
        self.pending_disk_health = Some(receiver);
    }

    fn provider(&mut self) -> Arc<WindowsKuduPerformanceMonitor> {
        Arc::clone(
            self.provider
                .get_or_insert_with(|| Arc::new(WindowsKuduPerformanceMonitor::default())),
        )
    }
}

fn show_temperatures(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    temperatures: &KuduPerformanceTemperatures,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{}: {}",
            crate::language::text(language, "windows_cpu_temperature"),
            format_celsius(temperatures.cpu_celsius, language)
        ));
        if let Some(maximum) = temperatures.cpu_max_celsius {
            ui.small(format!(
                "({}: {})",
                crate::language::text(language, "windows_cpu_max_temperature"),
                format_celsius(Some(maximum), language)
            ));
        }
    });

    if temperatures.gpus.is_empty() {
        ui.label(format!(
            "{}: {}",
            crate::language::text(language, "gpu"),
            crate::language::text(language, "windows_temperature_unavailable")
        ));
    } else {
        for gpu in &temperatures.gpus {
            show_gpu_temperature(ui, language, gpu);
        }
    }
}

fn show_gpu_temperature(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    gpu: &KuduGpuTemperature,
) {
    let name = if gpu.name.is_empty() {
        crate::language::text(language, "gpu")
    } else {
        gpu.name.as_str()
    };
    ui.label(format!("{name}: {}", format_celsius(gpu.celsius, language)));
}

fn show_disk_health(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    disks: &[KuduPerformanceDiskHealth],
) {
    for (index, disk) in disks.iter().enumerate() {
        if index > 0 {
            ui.separator();
        }
        ui.strong(format!("{} · {}", disk.device, disk.model));
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_type"),
                disk.disk_type
            ));
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_size"),
                format_bytes(disk.size_bytes)
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_health_status"),
                disk.health_status
            ));
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_temperature"),
                format_celsius(disk.temperature_celsius, language)
            ));
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_power_on_hours"),
                format_optional(disk.power_on_hours, language)
            ));
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_remaining_life"),
                disk.remaining_life_percent
                    .map(|value| format!("{value}%"))
                    .unwrap_or_else(|| unavailable(language))
            ));
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "windows_disk_media_errors"),
                format_optional(disk.media_errors, language)
            ));
        });
    }
}

fn show_error(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    label_key: &str,
    error: &ProviderError,
) {
    ui.colored_label(
        app_material::error(),
        crate::language::text(language, label_key),
    );
    match error {
        ProviderError::Detail(detail) => {
            ui.small(detail);
        }
        ProviderError::WorkerStopped => {
            ui.small(crate::language::text(
                language,
                "windows_sensor_worker_stopped",
            ));
        }
    }
}

fn format_celsius(value: Option<f64>, language: crate::language::Language) -> String {
    value
        .filter(|value| value.is_finite())
        .map(|value| format!("{value:.1} °C"))
        .unwrap_or_else(|| unavailable(language))
}

fn format_optional<T: ToString>(value: Option<T>, language: crate::language::Language) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| unavailable(language))
}

fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1_073_741_824.0;
    if bytes >= 1_073_741_824 {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else {
        format!("{:.0} MiB", bytes as f64 / 1_048_576.0)
    }
}

fn unavailable(language: crate::language::Language) -> String {
    crate::language::text(language, "windows_temperature_unavailable").to_owned()
}
