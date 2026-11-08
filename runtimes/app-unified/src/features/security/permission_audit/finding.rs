#[derive(Clone, Debug)]
pub struct Finding {
    pub bundle_identifier: String,
    pub services: Vec<String>,
    pub application_path: Option<String>,
    pub detail: String,
}
