#[derive(Clone, Debug)]
pub struct Finding {
    pub category: &'static str,
    pub severity: &'static str,
    pub title: String,
    pub detail: String,
    pub path: Option<String>,
}
