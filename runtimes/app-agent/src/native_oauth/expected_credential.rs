#[derive(Clone, Debug)]
pub(crate) struct ExpectedCredential {
    pub(super) access: String,
    pub(super) refresh: String,
    pub(super) expires: i64,
}
