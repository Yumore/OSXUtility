use crate::error::AppError;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentStoreCleanupStatus {
    Success,
    Partial,
    Failure,
}

impl ComponentStoreCleanupStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentStoreCommandResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_milliseconds: u128,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl ComponentStoreCommandResult {
    pub fn succeeded(&self) -> bool {
        !self.timed_out && !self.cancelled && self.exit_code == Some(0)
    }
}

pub fn component_store_cleanup_authorized(
    analysis: Option<&ComponentStoreCommandResult>,
    confirmed: bool,
    confirmation_phrase: &str,
) -> bool {
    analysis.is_some_and(ComponentStoreCommandResult::succeeded)
        && confirmed
        && confirmation_phrase == "CLEAN-DISM-COMPONENTS"
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentStoreCleanupResult {
    pub status: ComponentStoreCleanupStatus,
    pub analysis: ComponentStoreCommandResult,
    pub cleanup: ComponentStoreCommandResult,
    pub elapsed_milliseconds: u128,
    pub summary: String,
}

pub trait ComponentStoreCleanupProvider: Send + Sync {
    fn analyze(&self) -> Result<ComponentStoreCommandResult, AppError>;
    fn start_cleanup(&self) -> Result<ComponentStoreCommandResult, AppError>;
}

pub fn run_component_store_cleanup(
    provider: &dyn ComponentStoreCleanupProvider,
) -> Result<ComponentStoreCleanupResult, AppError> {
    let started = Instant::now();
    let analysis = provider.analyze()?;
    let cleanup = if analysis.succeeded() {
        provider.start_cleanup()?
    } else {
        ComponentStoreCommandResult {
            exit_code: None,
            stdout: String::new(),
            stderr: "组件存储分析未成功，已跳过清理操作。".to_owned(),
            elapsed_milliseconds: 0,
            timed_out: false,
            cancelled: analysis.cancelled,
        }
    };
    let analysis_succeeded = analysis.succeeded();
    let cleanup_succeeded = cleanup.succeeded();
    let status = match (analysis_succeeded, cleanup_succeeded) {
        (true, true) => ComponentStoreCleanupStatus::Success,
        (false, false) => ComponentStoreCleanupStatus::Failure,
        _ => ComponentStoreCleanupStatus::Partial,
    };
    let summary = match status {
        ComponentStoreCleanupStatus::Success => "组件存储分析和清理命令均成功完成。",
        ComponentStoreCleanupStatus::Partial => {
            "组件存储清理流程部分完成；请分别检查分析和清理命令结果。"
        }
        ComponentStoreCleanupStatus::Failure => {
            "组件存储分析与清理均未成功；请检查 DISM 输出和退出码。"
        }
    }
    .to_owned();
    Ok(ComponentStoreCleanupResult {
        status,
        analysis,
        cleanup,
        elapsed_milliseconds: started.elapsed().as_millis(),
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        component_store_cleanup_authorized, run_component_store_cleanup,
        ComponentStoreCleanupProvider, ComponentStoreCleanupStatus, ComponentStoreCommandResult,
    };
    use crate::error::AppError;
    use std::sync::Mutex;

    struct FakeProvider {
        results: Mutex<Vec<ComponentStoreCommandResult>>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl ComponentStoreCleanupProvider for FakeProvider {
        fn analyze(&self) -> Result<ComponentStoreCommandResult, AppError> {
            self.calls.lock().unwrap().push("AnalyzeComponentStore");
            Ok(self.results.lock().unwrap().remove(0))
        }

        fn start_cleanup(&self) -> Result<ComponentStoreCommandResult, AppError> {
            self.calls.lock().unwrap().push("StartComponentCleanup");
            Ok(self.results.lock().unwrap().remove(0))
        }
    }

    fn command(exit_code: Option<i32>, timed_out: bool) -> ComponentStoreCommandResult {
        ComponentStoreCommandResult {
            exit_code,
            stdout: String::new(),
            stderr: String::new(),
            elapsed_milliseconds: 1,
            timed_out,
            cancelled: false,
        }
    }

    #[test]
    fn runs_analysis_before_cleanup_and_reports_both_results() {
        let provider = FakeProvider {
            results: Mutex::new(vec![command(Some(0), false), command(Some(50), false)]),
            calls: Mutex::new(Vec::new()),
        };
        let result = run_component_store_cleanup(&provider).unwrap();
        assert_eq!(result.status, ComponentStoreCleanupStatus::Partial);
        assert_eq!(result.analysis.exit_code, Some(0));
        assert_eq!(result.cleanup.exit_code, Some(50));
        assert_eq!(
            *provider.calls.lock().unwrap(),
            ["AnalyzeComponentStore", "StartComponentCleanup"]
        );
    }

    #[test]
    fn reports_timeout_and_never_treats_it_as_success() {
        let provider = FakeProvider {
            results: Mutex::new(vec![command(Some(0), false), command(Some(0), true)]),
            calls: Mutex::new(Vec::new()),
        };
        let result = run_component_store_cleanup(&provider).unwrap();
        assert_eq!(result.status, ComponentStoreCleanupStatus::Partial);
        assert!(!result.cleanup.succeeded());
    }

    #[test]
    fn skips_irreversible_cleanup_when_analysis_fails_or_is_cancelled() {
        let mut cancelled = command(None, false);
        cancelled.cancelled = true;
        for failed in [command(Some(50), false), cancelled] {
            let provider = FakeProvider {
                results: Mutex::new(vec![failed]),
                calls: Mutex::new(Vec::new()),
            };
            let result = run_component_store_cleanup(&provider).unwrap();
            assert_eq!(result.status, ComponentStoreCleanupStatus::Failure);
            assert_eq!(
                provider.calls.lock().unwrap().as_slice(),
                ["AnalyzeComponentStore"]
            );
            assert!(result.cleanup.stderr.contains("跳过"));
        }
    }

    #[test]
    fn cleanup_requires_successful_analysis_confirmation_and_exact_phrase() {
        let analysis = command(Some(0), false);
        assert!(!component_store_cleanup_authorized(
            None,
            true,
            "CLEAN-DISM-COMPONENTS"
        ));
        assert!(!component_store_cleanup_authorized(
            Some(&analysis),
            false,
            "CLEAN-DISM-COMPONENTS"
        ));
        assert!(!component_store_cleanup_authorized(
            Some(&analysis),
            true,
            "clean-dism-components"
        ));
        assert!(component_store_cleanup_authorized(
            Some(&analysis),
            true,
            "CLEAN-DISM-COMPONENTS"
        ));
    }
}
