#[derive(Clone, Debug)]
pub(super) struct ActivationAttemptResult {
    pub succeeded: bool,
    pub cancelled: bool,
    pub timed_out: bool,
    pub exit_code: Option<i32>,
    pub elapsed_milliseconds: u128,
    pub output: String,
}
