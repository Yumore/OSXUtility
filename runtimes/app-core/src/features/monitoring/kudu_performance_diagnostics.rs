use crate::kudu_schedule::parse_rfc3339_epoch_millis;
use serde::Serialize;
use serde_json::{Map, Value};

pub const DIAGNOSTIC_RECORDING_VERSION: u8 = 1;
pub const DIAGNOSTIC_REPORT_VERSION: u8 = 1;
pub const DIAGNOSTIC_MAX_DURATION_MS: u32 = 900_000;
pub const DIAGNOSTIC_MAX_SAMPLES: usize = 901;
pub const DIAGNOSTIC_MAX_PROCESSES_PER_SAMPLE: usize = 5;
pub const DIAGNOSTIC_MAX_UPLOAD_BYTES: usize = 1_048_576;
const MAX_SAFE_BYTES: f64 = 1_125_899_906_842_624.0;
const MAX_PID: u32 = 2_147_483_647;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticMetric {
    CpuPercent,
    MemoryPercent,
    MemoryUsedBytes,
    DiskReadBytesPerSec,
    DiskWriteBytesPerSec,
    ProcessCpuPercent,
    ProcessMemoryBytes,
}

impl DiagnosticMetric {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "cpuPercent" => Some(Self::CpuPercent),
            "memoryPercent" => Some(Self::MemoryPercent),
            "memoryUsedBytes" => Some(Self::MemoryUsedBytes),
            "diskReadBytesPerSec" => Some(Self::DiskReadBytesPerSec),
            "diskWriteBytesPerSec" => Some(Self::DiskWriteBytesPerSec),
            "processCpuPercent" => Some(Self::ProcessCpuPercent),
            "processMemoryBytes" => Some(Self::ProcessMemoryBytes),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticPlatform {
    Win32,
    Darwin,
    Linux,
}

impl DiagnosticPlatform {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "win32" => Some(Self::Win32),
            "darwin" => Some(Self::Darwin),
            "linux" => Some(Self::Linux),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticConfidence {
    Low,
    Medium,
    High,
}

impl DiagnosticConfidence {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSessionState {
    Recording,
    Saved,
    Interrupted,
}

impl DiagnosticSessionState {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "recording" => Some(Self::Recording),
            "saved" => Some(Self::Saved),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticCloudStatus {
    Queued,
    Processing,
    Complete,
    Failed,
}

impl DiagnosticCloudStatus {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "queued" => Some(Self::Queued),
            "processing" => Some(Self::Processing),
            "complete" => Some(Self::Complete),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticAccessReason {
    Unlinked,
    Subscription,
    Authorization,
}

impl DiagnosticAccessReason {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "unlinked" => Some(Self::Unlinked),
            "subscription" => Some(Self::Subscription),
            "authorization" => Some(Self::Authorization),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticProcess {
    pub pid: u32,
    pub name: String,
    pub started_at: Option<String>,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: Option<f64>,
}

impl DiagnosticProcess {
    fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "process")?;
        let started_at =
            nullable_timestamp(required(object, "startedAt")?, 40, "process.startedAt")?;
        let process = Self {
            pid: integer(required(object, "pid")?, MAX_PID, "process.pid")?,
            name: string(required(object, "name")?, 80, false, "process.name")?.to_owned(),
            started_at,
            cpu_percent: nullable_number(
                required(object, "cpuPercent")?,
                100.0,
                "process.cpuPercent",
            )?,
            memory_bytes: nullable_number(
                required(object, "memoryBytes")?,
                MAX_SAFE_BYTES,
                "process.memoryBytes",
            )?,
        };
        process.validate()?;
        Ok(process)
    }

    fn validate(&self) -> Result<(), String> {
        if self.pid == 0 || self.pid > MAX_PID {
            return Err(invalid("process.pid"));
        }
        if !valid_text(&self.name, 80, false)
            || self
                .name
                .chars()
                .any(|character| matches!(character, '/' | '\\') || character <= '\u{1f}')
        {
            return Err(invalid("process.name"));
        }
        if self
            .started_at
            .as_deref()
            .is_some_and(|value| !valid_timestamp(value, 40))
        {
            return Err(invalid("process.startedAt"));
        }
        validate_optional_number(self.cpu_percent, 100.0, "process.cpuPercent")?;
        validate_optional_number(self.memory_bytes, MAX_SAFE_BYTES, "process.memoryBytes")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSample {
    pub t: u32,
    pub cpu_percent: Option<f64>,
    pub memory_percent: Option<f64>,
    pub memory_used_bytes: Option<f64>,
    pub disk_read_bytes_per_sec: Option<f64>,
    pub disk_write_bytes_per_sec: Option<f64>,
    pub processes: Vec<DiagnosticProcess>,
}

impl DiagnosticSample {
    fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "sample")?;
        let processes = array(required(object, "processes")?, "sample.processes")?
            .iter()
            .map(DiagnosticProcess::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            t: integer(
                required(object, "t")?,
                DIAGNOSTIC_MAX_DURATION_MS,
                "sample.t",
            )?,
            cpu_percent: nullable_number(
                required(object, "cpuPercent")?,
                100.0,
                "sample.cpuPercent",
            )?,
            memory_percent: nullable_number(
                required(object, "memoryPercent")?,
                100.0,
                "sample.memoryPercent",
            )?,
            memory_used_bytes: nullable_number(
                required(object, "memoryUsedBytes")?,
                MAX_SAFE_BYTES,
                "sample.memoryUsedBytes",
            )?,
            disk_read_bytes_per_sec: nullable_number(
                required(object, "diskReadBytesPerSec")?,
                MAX_SAFE_BYTES,
                "sample.diskReadBytesPerSec",
            )?,
            disk_write_bytes_per_sec: nullable_number(
                required(object, "diskWriteBytesPerSec")?,
                MAX_SAFE_BYTES,
                "sample.diskWriteBytesPerSec",
            )?,
            processes,
        })
    }

    fn validate(&self, total_memory_bytes: f64, duration_ms: u32) -> Result<(), String> {
        if self.t > duration_ms || self.processes.len() > DIAGNOSTIC_MAX_PROCESSES_PER_SAMPLE {
            return Err(invalid("sample bounds"));
        }
        validate_optional_number(self.cpu_percent, 100.0, "sample.cpuPercent")?;
        validate_optional_number(self.memory_percent, 100.0, "sample.memoryPercent")?;
        validate_optional_number(
            self.memory_used_bytes,
            total_memory_bytes,
            "sample.memoryUsedBytes",
        )?;
        validate_optional_number(
            self.disk_read_bytes_per_sec,
            MAX_SAFE_BYTES,
            "sample.diskReadBytesPerSec",
        )?;
        validate_optional_number(
            self.disk_write_bytes_per_sec,
            MAX_SAFE_BYTES,
            "sample.diskWriteBytesPerSec",
        )?;
        for process in &self.processes {
            process.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSystem {
    pub platform: DiagnosticPlatform,
    pub cpu_model: String,
    pub logical_cores: u32,
    pub total_memory_bytes: f64,
    pub os_version: String,
}

impl DiagnosticSystem {
    fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "system")?;
        let platform = DiagnosticPlatform::parse(required(object, "platform")?)
            .ok_or_else(|| invalid("system.platform"))?;
        let system = Self {
            platform,
            cpu_model: string(required(object, "cpuModel")?, 160, false, "system.cpuModel")?
                .to_owned(),
            logical_cores: integer(
                required(object, "logicalCores")?,
                1024,
                "system.logicalCores",
            )?,
            total_memory_bytes: number(
                required(object, "totalMemoryBytes")?,
                MAX_SAFE_BYTES,
                "system.totalMemoryBytes",
            )?,
            os_version: string(
                required(object, "osVersion")?,
                160,
                false,
                "system.osVersion",
            )?
            .to_owned(),
        };
        system.validate()?;
        Ok(system)
    }

    fn validate(&self) -> Result<(), String> {
        if !valid_text(&self.cpu_model, 160, false)
            || !valid_text(&self.os_version, 160, false)
            || self.logical_cores == 0
            || self.logical_cores > 1024
            || !self.total_memory_bytes.is_finite()
            || self.total_memory_bytes <= 0.0
            || self.total_memory_bytes > MAX_SAFE_BYTES
        {
            return Err(invalid("system"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticRecording {
    pub version: u8,
    pub record_id: String,
    pub started_at: String,
    pub duration_ms: u32,
    pub system: DiagnosticSystem,
    pub samples: Vec<DiagnosticSample>,
}

impl DiagnosticRecording {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "recording")?;
        if !version_is(required(object, "version")?, DIAGNOSTIC_RECORDING_VERSION) {
            return Err(invalid("recording.version"));
        }
        let system = DiagnosticSystem::from_value(required(object, "system")?)?;
        let samples = array(required(object, "samples")?, "recording.samples")?
            .iter()
            .map(DiagnosticSample::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let recording = Self {
            version: DIAGNOSTIC_RECORDING_VERSION,
            record_id: string(
                required(object, "recordId")?,
                36,
                false,
                "recording.recordId",
            )?
            .to_owned(),
            started_at: string(
                required(object, "startedAt")?,
                40,
                false,
                "recording.startedAt",
            )?
            .to_owned(),
            duration_ms: integer(
                required(object, "durationMs")?,
                DIAGNOSTIC_MAX_DURATION_MS,
                "recording.durationMs",
            )?,
            system,
            samples,
        };
        recording.validate()?;
        Ok(recording)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != DIAGNOSTIC_RECORDING_VERSION
            || !valid_diagnostic_id(&self.record_id)
            || !valid_timestamp(&self.started_at, 40)
            || self.duration_ms > DIAGNOSTIC_MAX_DURATION_MS
            || self.samples.len() > DIAGNOSTIC_MAX_SAMPLES
        {
            return Err(invalid("recording"));
        }
        self.system.validate()?;
        let mut previous = None;
        for sample in &self.samples {
            if previous.is_some_and(|time| sample.t <= time) {
                return Err(invalid("recording.samples order"));
            }
            sample.validate(self.system.total_memory_bytes, self.duration_ms)?;
            previous = Some(sample.t);
        }
        Ok(())
    }

    /// Construct a new upload-only recording from validated fields.
    pub fn upload_allow_list(&self, include_processes: bool) -> Result<Self, String> {
        self.validate()?;
        let upload = Self {
            version: DIAGNOSTIC_RECORDING_VERSION,
            record_id: self.record_id.clone(),
            started_at: self.started_at.clone(),
            duration_ms: self.duration_ms,
            system: DiagnosticSystem {
                platform: self.system.platform,
                cpu_model: self.system.cpu_model.clone(),
                logical_cores: self.system.logical_cores,
                total_memory_bytes: self.system.total_memory_bytes,
                os_version: self.system.os_version.clone(),
            },
            samples: self
                .samples
                .iter()
                .map(|sample| DiagnosticSample {
                    t: sample.t,
                    cpu_percent: sample.cpu_percent,
                    memory_percent: sample.memory_percent,
                    memory_used_bytes: sample.memory_used_bytes,
                    disk_read_bytes_per_sec: sample.disk_read_bytes_per_sec,
                    disk_write_bytes_per_sec: sample.disk_write_bytes_per_sec,
                    processes: if include_processes {
                        sample
                            .processes
                            .iter()
                            .map(|process| DiagnosticProcess {
                                pid: process.pid,
                                name: process.name.clone(),
                                started_at: process.started_at.clone(),
                                cpu_percent: process.cpu_percent,
                                memory_bytes: process.memory_bytes,
                            })
                            .collect()
                    } else {
                        Vec::new()
                    },
                })
                .collect(),
        };
        upload.validate()?;
        Ok(upload)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticEvidence {
    pub metric: DiagnosticMetric,
    pub start_ms: u32,
    pub end_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticFinding {
    pub title: String,
    pub confidence: DiagnosticConfidence,
    pub observation: String,
    pub interpretation: String,
    pub next_steps: Vec<String>,
    pub evidence: Vec<DiagnosticEvidence>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub version: u8,
    pub analyzer_version: String,
    pub generated_at: String,
    pub summary: String,
    pub findings: Vec<DiagnosticFinding>,
    pub limitations: Vec<String>,
}

impl DiagnosticReport {
    pub fn from_value(value: &Value, duration_ms: u32) -> Result<Self, String> {
        let object = object(value, "report")?;
        if !version_is(required(object, "version")?, DIAGNOSTIC_REPORT_VERSION) {
            return Err(invalid("report.version"));
        }
        let findings = array(required(object, "findings")?, "report.findings")?
            .iter()
            .map(DiagnosticFinding::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let report = Self {
            version: DIAGNOSTIC_REPORT_VERSION,
            analyzer_version: string(
                required(object, "analyzerVersion")?,
                80,
                false,
                "report.analyzerVersion",
            )?
            .to_owned(),
            generated_at: string(
                required(object, "generatedAt")?,
                40,
                false,
                "report.generatedAt",
            )?
            .to_owned(),
            summary: string(required(object, "summary")?, 1500, false, "report.summary")?
                .to_owned(),
            findings,
            limitations: string_array(
                required(object, "limitations")?,
                8,
                500,
                false,
                "report.limitations",
            )?,
        };
        report.validate(duration_ms)?;
        Ok(report)
    }

    pub fn validate(&self, duration_ms: u32) -> Result<(), String> {
        if self.version != DIAGNOSTIC_REPORT_VERSION
            || duration_ms > DIAGNOSTIC_MAX_DURATION_MS
            || !valid_text(&self.analyzer_version, 80, false)
            || !valid_timestamp(&self.generated_at, 40)
            || !valid_text(&self.summary, 1500, false)
            || self.limitations.len() > 8
            || self
                .limitations
                .iter()
                .any(|value| !valid_text(value, 500, false))
            || self.findings.len() > 8
        {
            return Err(invalid("report"));
        }
        for finding in &self.findings {
            if !valid_text(&finding.title, 160, false)
                || !valid_text(&finding.observation, 1200, false)
                || !valid_text(&finding.interpretation, 1200, false)
                || finding.next_steps.is_empty()
                || finding.next_steps.len() > 5
                || finding
                    .next_steps
                    .iter()
                    .any(|value| !valid_text(value, 400, false))
                || finding.evidence.is_empty()
                || finding.evidence.len() > 5
                || finding
                    .evidence
                    .iter()
                    .any(|item| item.start_ms > item.end_ms || item.end_ms > duration_ms)
            {
                return Err(invalid("report.finding"));
            }
        }
        Ok(())
    }
}

impl DiagnosticFinding {
    fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "report.finding")?;
        let confidence = DiagnosticConfidence::parse(required(object, "confidence")?)
            .ok_or_else(|| invalid("report.finding.confidence"))?;
        let evidence = array(required(object, "evidence")?, "report.finding.evidence")?
            .iter()
            .map(DiagnosticEvidence::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            title: string(
                required(object, "title")?,
                160,
                false,
                "report.finding.title",
            )?
            .to_owned(),
            confidence,
            observation: string(
                required(object, "observation")?,
                1200,
                false,
                "report.finding.observation",
            )?
            .to_owned(),
            interpretation: string(
                required(object, "interpretation")?,
                1200,
                false,
                "report.finding.interpretation",
            )?
            .to_owned(),
            next_steps: string_array(
                required(object, "nextSteps")?,
                5,
                400,
                false,
                "report.finding.nextSteps",
            )?,
            evidence,
        })
    }
}

impl DiagnosticEvidence {
    fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "report.finding.evidence")?;
        let metric = DiagnosticMetric::parse(required(object, "metric")?)
            .ok_or_else(|| invalid("report.finding.evidence.metric"))?;
        Ok(Self {
            metric,
            start_ms: integer(
                required(object, "startMs")?,
                DIAGNOSTIC_MAX_DURATION_MS,
                "report.finding.evidence.startMs",
            )?,
            end_ms: integer(
                required(object, "endMs")?,
                DIAGNOSTIC_MAX_DURATION_MS,
                "report.finding.evidence.endMs",
            )?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCloudResult {
    pub record_id: String,
    pub status: DiagnosticCloudStatus,
    pub report: Option<DiagnosticReport>,
    pub error_code: Option<String>,
    pub expires_at: String,
}

impl DiagnosticCloudResult {
    pub fn from_value(value: &Value, expected_id: &str, duration_ms: u32) -> Result<Self, String> {
        let object = object(value, "cloud result")?;
        let status = DiagnosticCloudStatus::parse(required(object, "status")?)
            .ok_or_else(|| invalid("cloud.status"))?;
        let report_value = required(object, "report")?;
        let report = if report_value.is_null() {
            None
        } else {
            Some(DiagnosticReport::from_value(report_value, duration_ms)?)
        };
        let error_code =
            nullable_string(required(object, "errorCode")?, 80, true, "cloud.errorCode")?;
        let result = Self {
            record_id: string(required(object, "recordId")?, 36, false, "cloud.recordId")?
                .to_owned(),
            status,
            report,
            error_code,
            expires_at: string(required(object, "expiresAt")?, 40, false, "cloud.expiresAt")?
                .to_owned(),
        };
        result.validate(expected_id, duration_ms)?;
        Ok(result)
    }

    pub fn validate(&self, expected_id: &str, duration_ms: u32) -> Result<(), String> {
        if !valid_diagnostic_id(&self.record_id)
            || self.record_id != expected_id
            || !valid_timestamp(&self.expires_at, 40)
            || self
                .error_code
                .as_deref()
                .is_some_and(|value| !valid_text(value, 80, true))
        {
            return Err(invalid("cloud result"));
        }
        match (self.status, self.report.as_ref()) {
            (DiagnosticCloudStatus::Complete, Some(report)) => report.validate(duration_ms),
            (DiagnosticCloudStatus::Complete, None) => Err(invalid("cloud.report")),
            (_, None) => Ok(()),
            (_, Some(_)) => Err(invalid("cloud.report")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticUploadConsent {
    pub consent_at: String,
    pub include_processes: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSession {
    pub recording: DiagnosticRecording,
    pub title: String,
    pub notes: String,
    pub pinned: bool,
    pub state: DiagnosticSessionState,
    pub cloud: Option<DiagnosticCloudResult>,
    /// Contains only renderer-safe consent details; account/key fingerprints are never modeled.
    pub upload: Option<DiagnosticUploadConsent>,
}

impl DiagnosticSession {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let fields = object(value, "session")?;
        let recording = DiagnosticRecording::from_value(required(fields, "recording")?)?;
        let cloud_value = required(fields, "cloud")?;
        let cloud = if cloud_value.is_null() {
            None
        } else {
            Some(DiagnosticCloudResult::from_value(
                cloud_value,
                &recording.record_id,
                recording.duration_ms,
            )?)
        };
        let upload_value = required(fields, "upload")?;
        let upload = if upload_value.is_null() {
            None
        } else {
            let upload = object(upload_value, "session.upload")?;
            Some(DiagnosticUploadConsent {
                consent_at: timestamp(
                    required(upload, "consentAt")?,
                    40,
                    "session.upload.consentAt",
                )?,
                include_processes: boolean(
                    required(upload, "includeProcesses")?,
                    "session.upload.includeProcesses",
                )?,
            })
        };
        let state = DiagnosticSessionState::parse(required(fields, "state")?)
            .ok_or_else(|| invalid("session.state"))?;
        let session = Self {
            recording,
            title: string(required(fields, "title")?, 120, true, "session.title")?.to_owned(),
            notes: string(required(fields, "notes")?, 2000, true, "session.notes")?.to_owned(),
            pinned: boolean(required(fields, "pinned")?, "session.pinned")?,
            state,
            cloud,
            upload,
        };
        session.validate()?;
        Ok(session)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.recording.validate()?;
        if !valid_text(&self.title, 120, true) || !valid_text(&self.notes, 2000, true) {
            return Err(invalid("session details"));
        }
        if let Some(cloud) = &self.cloud {
            cloud.validate(&self.recording.record_id, self.recording.duration_ms)?;
        }
        if let Some(upload) = &self.upload {
            if !valid_timestamp(&upload.consent_at, 40) {
                return Err(invalid("session.upload.consentAt"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSummary {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    pub state: DiagnosticSessionState,
    pub started_at: String,
    pub duration_ms: u32,
    pub samples: u32,
    pub cloud_status: Option<DiagnosticCloudStatus>,
}

impl DiagnosticSummary {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "summary")?;
        let cloud_status_value = required(object, "cloudStatus")?;
        let cloud_status = if cloud_status_value.is_null() {
            None
        } else {
            Some(
                DiagnosticCloudStatus::parse(cloud_status_value)
                    .ok_or_else(|| invalid("summary.cloudStatus"))?,
            )
        };
        let summary = Self {
            id: string(required(object, "id")?, 36, false, "summary.id")?.to_owned(),
            title: string(required(object, "title")?, 120, true, "summary.title")?.to_owned(),
            pinned: boolean(required(object, "pinned")?, "summary.pinned")?,
            state: DiagnosticSessionState::parse(required(object, "state")?)
                .ok_or_else(|| invalid("summary.state"))?,
            started_at: string(
                required(object, "startedAt")?,
                40,
                false,
                "summary.startedAt",
            )?
            .to_owned(),
            duration_ms: integer(
                required(object, "durationMs")?,
                DIAGNOSTIC_MAX_DURATION_MS,
                "summary.durationMs",
            )?,
            samples: integer(
                required(object, "samples")?,
                DIAGNOSTIC_MAX_SAMPLES as u32,
                "summary.samples",
            )?,
            cloud_status,
        };
        summary.validate()?;
        Ok(summary)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_diagnostic_id(&self.id)
            || !valid_text(&self.title, 120, true)
            || !valid_timestamp(&self.started_at, 40)
            || self.duration_ms > DIAGNOSTIC_MAX_DURATION_MS
            || self.samples as usize > DIAGNOSTIC_MAX_SAMPLES
        {
            return Err(invalid("summary"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticPreview {
    pub token: String,
    pub json: String,
    pub bytes: usize,
    pub include_processes: bool,
}

impl DiagnosticPreview {
    pub fn new(
        token: String,
        recording: &DiagnosticRecording,
        include_processes: bool,
    ) -> Result<Self, String> {
        if !valid_diagnostic_id(&token) {
            return Err(invalid("preview.token"));
        }
        let recording = recording.upload_allow_list(include_processes)?;
        let json = serialize_upload_body(&recording)?;
        let bytes = json.len();
        if bytes > DIAGNOSTIC_MAX_UPLOAD_BYTES {
            return Err(invalid("preview size"));
        }
        Ok(Self {
            token,
            json,
            bytes,
            include_processes,
        })
    }

    /// Parse a preview and rebuild its JSON from the validated upload allow-list.
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let fields = object(value, "preview")?;
        let token = string(required(fields, "token")?, 36, false, "preview.token")?.to_owned();
        let raw_json = string(
            required(fields, "json")?,
            DIAGNOSTIC_MAX_UPLOAD_BYTES,
            false,
            "preview.json",
        )?;
        let declared_bytes = integer(
            required(fields, "bytes")?,
            DIAGNOSTIC_MAX_UPLOAD_BYTES as u32,
            "preview.bytes",
        )? as usize;
        let include_processes = boolean(
            required(fields, "includeProcesses")?,
            "preview.includeProcesses",
        )?;
        if raw_json.len() != declared_bytes {
            return Err(invalid("preview.bytes"));
        }
        let body: Value = serde_json::from_str(raw_json).map_err(|_| invalid("preview.json"))?;
        let body_fields = object(&body, "preview body")?;
        if required(body_fields, "consent")?.as_bool() != Some(true) {
            return Err(invalid("preview.consent"));
        }
        let recording = DiagnosticRecording::from_value(required(body_fields, "recording")?)?;
        Self::new(token, &recording, include_processes)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCapabilities {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_reason: Option<DiagnosticAccessReason>,
    pub required_plan: String,
    pub retention_days: u32,
    pub provider: String,
}

impl DiagnosticCapabilities {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let object = object(value, "capabilities")?;
        let access_reason = match object.get("accessReason") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                DiagnosticAccessReason::parse(value)
                    .ok_or_else(|| invalid("capabilities.accessReason"))?,
            ),
        };
        let capabilities = Self {
            available: boolean(required(object, "available")?, "capabilities.available")?,
            access_reason,
            required_plan: string(
                required(object, "requiredPlan")?,
                80,
                false,
                "capabilities.requiredPlan",
            )?
            .to_owned(),
            retention_days: integer(
                required(object, "retentionDays")?,
                3650,
                "capabilities.retentionDays",
            )?,
            provider: string(
                required(object, "provider")?,
                80,
                false,
                "capabilities.provider",
            )?
            .to_owned(),
        };
        capabilities.validate()?;
        Ok(capabilities)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_text(&self.required_plan, 80, false)
            || !valid_text(&self.provider, 80, false)
            || self.required_plan != "Pro"
            || self.provider != "OpenAI"
            || self.retention_days != 7
        {
            return Err(invalid("capabilities"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticRecordingStats {
    pub cpu_mean: Option<f64>,
    pub memory_mean: Option<f64>,
    pub missing_ticks: u32,
}

pub fn diagnostic_stats(recording: &DiagnosticRecording) -> DiagnosticRecordingStats {
    let mean = |select: fn(&DiagnosticSample) -> Option<f64>| {
        let mut total = 0.0;
        let mut count = 0_u32;
        for sample in &recording.samples {
            if let Some(value) = select(sample) {
                total += value;
                count += 1;
            }
        }
        (count > 0).then_some(total / f64::from(count))
    };
    DiagnosticRecordingStats {
        cpu_mean: mean(|sample| sample.cpu_percent),
        memory_mean: mean(|sample| sample.memory_percent),
        missing_ticks: (recording.duration_ms / 1000 + 1)
            .saturating_sub(recording.samples.len().min(u32::MAX as usize) as u32),
    }
}

/// Serialize the explicit consent envelope and freshly allow-listed recording.
pub fn serialize_diagnostic_upload(
    recording: &DiagnosticRecording,
    include_processes: bool,
) -> Result<String, String> {
    let recording = recording.upload_allow_list(include_processes)?;
    serialize_upload_body(&recording)
}

#[derive(Serialize)]
struct DiagnosticUploadBody<'a> {
    consent: bool,
    recording: &'a DiagnosticRecording,
}

fn serialize_upload_body(recording: &DiagnosticRecording) -> Result<String, String> {
    let body = DiagnosticUploadBody {
        consent: true,
        recording,
    };
    let json = serde_json::to_string(&body).map_err(|_| invalid("upload serialization"))?;
    if json.len() > DIAGNOSTIC_MAX_UPLOAD_BYTES {
        return Err(invalid("upload size"));
    }
    Ok(json)
}

fn object<'a>(value: &'a Value, field: &str) -> Result<&'a Map<String, Value>, String> {
    value.as_object().ok_or_else(|| invalid(field))
}

fn required<'a>(object: &'a Map<String, Value>, field: &str) -> Result<&'a Value, String> {
    object.get(field).ok_or_else(|| invalid(field))
}

fn array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], String> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(field))
}

fn string<'a>(
    value: &'a Value,
    max: usize,
    allow_empty: bool,
    field: &str,
) -> Result<&'a str, String> {
    let value = value.as_str().ok_or_else(|| invalid(field))?;
    if !valid_text(value, max, allow_empty) {
        return Err(invalid(field));
    }
    Ok(value)
}

fn nullable_string(
    value: &Value,
    max: usize,
    allow_empty: bool,
    field: &str,
) -> Result<Option<String>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        Ok(Some(string(value, max, allow_empty, field)?.to_owned()))
    }
}

fn string_array(
    value: &Value,
    max_items: usize,
    max_length: usize,
    allow_empty: bool,
    field: &str,
) -> Result<Vec<String>, String> {
    let values = array(value, field)?;
    if values.len() > max_items {
        return Err(invalid(field));
    }
    values
        .iter()
        .map(|value| string(value, max_length, allow_empty, field).map(str::to_owned))
        .collect()
}

fn number(value: &Value, max: f64, field: &str) -> Result<f64, String> {
    let value = value.as_f64().ok_or_else(|| invalid(field))?;
    if !value.is_finite() || value < 0.0 || value > max {
        return Err(invalid(field));
    }
    Ok(value)
}

fn nullable_number(value: &Value, max: f64, field: &str) -> Result<Option<f64>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        number(value, max, field).map(Some)
    }
}

fn integer(value: &Value, max: u32, field: &str) -> Result<u32, String> {
    let value = number(value, f64::from(max), field)?;
    if value.fract() != 0.0 {
        return Err(invalid(field));
    }
    Ok(value as u32)
}

fn boolean(value: &Value, field: &str) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| invalid(field))
}

fn nullable_timestamp(value: &Value, max: usize, field: &str) -> Result<Option<String>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        timestamp(value, max, field).map(Some)
    }
}

fn timestamp(value: &Value, max: usize, field: &str) -> Result<String, String> {
    let value = string(value, max, false, field)?;
    if !valid_timestamp(value, max) {
        return Err(invalid(field));
    }
    Ok(value.to_owned())
}

fn valid_timestamp(value: &str, max: usize) -> bool {
    valid_text(value, max, false) && parse_rfc3339_epoch_millis(value).is_some()
}

fn valid_text(value: &str, max: usize, allow_empty: bool) -> bool {
    let length = value.encode_utf16().count();
    (allow_empty || length > 0) && length <= max
}

fn validate_optional_number(value: Option<f64>, max: f64, field: &str) -> Result<(), String> {
    if value.is_some_and(|number| !number.is_finite() || number < 0.0 || number > max) {
        Err(invalid(field))
    } else {
        Ok(())
    }
}

fn version_is(value: &Value, expected: u8) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number == f64::from(expected))
}

pub fn valid_diagnostic_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                *byte == b'-'
            } else if index == 14 {
                matches!(*byte, b'1'..=b'5')
            } else if index == 19 {
                matches!(*byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn invalid(field: &str) -> String {
    format!("Invalid performance diagnostic {field}.")
}
