#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationStatus {
    Success,
    Preview,
    Partial,
    Skipped,
    Failure,
    Cancelled,
    /// The monitor observed completion but did not receive the operation's typed outcome.
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Trace,
    Info,
    Warning,
    Error,
}
