#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ApplicationClassification {
    ManualReinstallRequired,
    UnknownInstallLocation,
    InstalledOutsideSystemDrive,
}

impl ApplicationClassification {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ManualReinstallRequired => "ManualReinstallRequired",
            Self::UnknownInstallLocation => "UnknownInstallLocation",
            Self::InstalledOutsideSystemDrive => "InstalledOutsideSystemDrive",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledApplication {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub install_location: String,
    pub classification: ApplicationClassification,
    pub acknowledged: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledApplicationsAudit {
    pub applications: Vec<InstalledApplication>,
    pub portable_candidates: Vec<PortableMigrationCandidate>,
    pub manual_reinstall_required_count: usize,
    pub unacknowledged_installed_count: usize,
    pub pending_portable_candidates_count: usize,
    pub ready_for_cleanup: bool,
    pub configuration_error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortableMigrationCandidate {
    pub name: String,
    pub source_path: String,
    pub target_path: String,
    pub eligible: bool,
    pub reason: String,
    pub byte_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MigrationSpaceStatus {
    NotChecked,
    EnoughSpace,
    InsufficientSpace,
}

impl MigrationSpaceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotChecked => "NotChecked",
            Self::EnoughSpace => "EnoughSpace",
            Self::InsufficientSpace => "InsufficientSpace",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrationCandidatePreflight {
    pub name: String,
    pub source_path: String,
    pub target_path: String,
    pub candidate_status: String,
    pub byte_count: u64,
    pub available_bytes: Option<u64>,
    pub required_bytes: Option<u64>,
    pub space_status: MigrationSpaceStatus,
    pub reason: String,
}

pub fn build_migration_preflight(
    candidates: &[PortableMigrationCandidate],
    destination_available_bytes: Option<u64>,
) -> Vec<MigrationCandidatePreflight> {
    candidates
        .iter()
        .map(|candidate| {
            let required_bytes = candidate.eligible.then(|| {
                candidate
                    .byte_count
                    .saturating_mul(2)
                    .saturating_add(268_435_456)
            });
            let available_bytes = candidate
                .eligible
                .then_some(destination_available_bytes)
                .flatten();
            let space_status = match (candidate.eligible, available_bytes, required_bytes) {
                (true, Some(available), Some(required)) if available > required => {
                    MigrationSpaceStatus::EnoughSpace
                }
                (true, Some(_), Some(_)) => MigrationSpaceStatus::InsufficientSpace,
                _ => MigrationSpaceStatus::NotChecked,
            };
            let reason = match space_status {
                MigrationSpaceStatus::EnoughSpace => "EnoughSpace".to_owned(),
                MigrationSpaceStatus::InsufficientSpace => "InsufficientSpace".to_owned(),
                MigrationSpaceStatus::NotChecked => candidate.reason.clone(),
            };
            MigrationCandidatePreflight {
                name: candidate.name.clone(),
                source_path: candidate.source_path.clone(),
                target_path: candidate.target_path.clone(),
                candidate_status: if candidate.eligible {
                    "Eligible".to_owned()
                } else {
                    "Excluded".to_owned()
                },
                byte_count: candidate.byte_count,
                available_bytes,
                required_bytes,
                space_status,
                reason,
            }
        })
        .collect()
}

pub trait InstalledApplicationsProvider: Send + Sync {
    fn collect(
        &self,
        system_drive_root: &str,
        destination_drive_root: Option<&str>,
    ) -> InstalledApplicationsAudit;

    fn collect_with_config_directory(
        &self,
        system_drive_root: &str,
        destination_drive_root: Option<&str>,
        _config_directory: Option<&std::path::Path>,
    ) -> InstalledApplicationsAudit {
        self.collect(system_drive_root, destination_drive_root)
    }
}

#[cfg(test)]
mod tests {
    use super::{build_migration_preflight, MigrationSpaceStatus, PortableMigrationCandidate};

    fn candidate(eligible: bool) -> PortableMigrationCandidate {
        PortableMigrationCandidate {
            name: "Portable".to_owned(),
            source_path: "C:\\Portable".to_owned(),
            target_path: "D:\\Portable".to_owned(),
            eligible,
            reason: "candidate reason".to_owned(),
            byte_count: 100,
        }
    }

    #[test]
    fn requires_strictly_more_than_double_size_plus_256_mib() {
        let required = 268_435_656;
        let exact = build_migration_preflight(&[candidate(true)], Some(required));
        assert_eq!(exact[0].required_bytes, Some(required));
        assert_eq!(
            exact[0].space_status,
            MigrationSpaceStatus::InsufficientSpace
        );
        let enough = build_migration_preflight(&[candidate(true)], Some(required + 1));
        assert_eq!(enough[0].space_status, MigrationSpaceStatus::EnoughSpace);
    }

    #[test]
    fn excluded_candidates_are_not_space_checked() {
        let preflight = build_migration_preflight(&[candidate(false)], Some(u64::MAX));
        assert_eq!(preflight[0].space_status, MigrationSpaceStatus::NotChecked);
        assert_eq!(preflight[0].reason, "candidate reason");
    }
}
