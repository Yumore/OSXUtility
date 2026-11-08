use std::fmt;

const MAX_PACKAGE_BYTES: usize = 255;
const MAX_COMPONENT_BYTES: usize = 512;
const MAX_TITLE_BYTES: usize = 256;

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidPageIdentityExpectation {
    owner_package: String,
    owner_component: String,
    title: String,
}

impl fmt::Debug for AndroidPageIdentityExpectation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidPageIdentityExpectation")
            .field("owner_package", &"<redacted>")
            .field("owner_component", &"<redacted>")
            .field("title", &"<redacted>")
            .finish()
    }
}

impl AndroidPageIdentityExpectation {
    pub fn new(
        owner_package: impl Into<String>,
        owner_component: impl Into<String>,
        title: impl Into<String>,
    ) -> Result<Self, &'static str> {
        let owner_package = owner_package.into();
        let owner_component = owner_component.into();
        let title = title.into();
        if !valid_package(&owner_package) {
            return Err("Android 页面归属包名无效。");
        }
        if !valid_component(&owner_component) {
            return Err("Android 页面归属组件无效。");
        }
        if title.len() > MAX_TITLE_BYTES || title.chars().any(char::is_control) {
            return Err("Android 页面标题超长或含控制字符。");
        }
        let title = title.trim().to_owned();
        if title.is_empty() {
            return Err("Android 页面标题为空、超长或含控制字符。");
        }
        Ok(Self {
            owner_package,
            owner_component,
            title,
        })
    }

    pub fn owner_package(&self) -> &str {
        &self.owner_package
    }

    pub fn owner_component(&self) -> &str {
        &self.owner_component
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidPageIdentityOutcome {
    Matched,
    WindowOwnerChanged,
    WindowOwnerUnknown,
    WindowOwnerMismatch,
    PageTitleNotFound,
    PageTitleAmbiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidPageIdentityObservation {
    pub outcome: AndroidPageIdentityOutcome,
    pub exact_title_matches: u16,
}

fn valid_package(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PACKAGE_BYTES
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn valid_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_COMPONENT_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.$-".contains(&byte))
}
