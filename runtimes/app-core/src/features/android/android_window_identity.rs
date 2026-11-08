use std::fmt;

const MAX_WINDOW_DUMP_BYTES: usize = 4 * 1024 * 1024;
const MAX_PACKAGE_BYTES: usize = 255;
const MAX_COMPONENT_BYTES: usize = 512;

/// Identifies the owner printed for one Android window-manager focus field.
///
/// This is diagnostic output only. It does not prove the active settings page, its controls, or
/// that any UI action would be safe.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidWindowOwner {
    pub package_name: String,
    pub component_name: String,
}

impl fmt::Debug for AndroidWindowOwner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidWindowOwner")
            .field("package_name", &"<redacted>")
            .field("component_name", &"<redacted>")
            .finish()
    }
}

/// One field from `dumpsys window`, kept separate because the focused window and focused app can
/// legitimately differ (for example, an IME or system overlay can own the focused window).
#[derive(Clone, Eq, PartialEq)]
pub enum AndroidWindowOwnerObservation {
    NotReported,
    NoFocus,
    Observed(AndroidWindowOwner),
    Unknown,
}

impl fmt::Debug for AndroidWindowOwnerObservation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReported => formatter.write_str("NotReported"),
            Self::NoFocus => formatter.write_str("NoFocus"),
            Self::Observed(_) => formatter.write_str("Observed(<redacted>)"),
            Self::Unknown => formatter.write_str("Unknown"),
        }
    }
}

/// A bounded, read-only summary of two window-manager fields. These are window ownership hints,
/// not stable page identity and not authorization for navigation, tapping, or device changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidWindowIdentitySnapshot {
    pub current_focus: AndroidWindowOwnerObservation,
    pub focused_app: AndroidWindowOwnerObservation,
}

impl AndroidWindowIdentitySnapshot {
    pub fn unknown() -> Self {
        Self {
            current_focus: AndroidWindowOwnerObservation::Unknown,
            focused_app: AndroidWindowOwnerObservation::Unknown,
        }
    }
}

/// Parses only exact, bounded `mCurrentFocus` and `mFocusedApp` summary lines.
///
/// Missing, malformed, conflicting, truncated, or oversized evidence is never guessed. Multiple
/// display records are treated as ambiguous rather than selecting the first. A reported owner
/// still does not establish which page is displayed or whether its controls match a recipe.
pub fn parse_android_window_identity(output: &str) -> AndroidWindowIdentitySnapshot {
    if output.is_empty() || output.len() > MAX_WINDOW_DUMP_BYTES {
        return AndroidWindowIdentitySnapshot::unknown();
    }

    AndroidWindowIdentitySnapshot {
        current_focus: parse_focus_field(output, "mCurrentFocus"),
        focused_app: parse_focus_field(output, "mFocusedApp"),
    }
}

fn parse_focus_field(output: &str, field: &str) -> AndroidWindowOwnerObservation {
    let mut found = false;
    let mut value: Option<Option<AndroidWindowOwner>> = None;

    for line in output.lines() {
        let line = line.trim_start();
        if !line.starts_with(field) {
            continue;
        }
        let remainder = &line[field.len()..];
        if remainder
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            continue;
        }
        let Some(raw_value) = remainder.strip_prefix('=') else {
            return AndroidWindowOwnerObservation::Unknown;
        };
        let Some(parsed) = parse_focus_value(raw_value) else {
            return AndroidWindowOwnerObservation::Unknown;
        };
        if found {
            // Focus summaries can be emitted once per display. Without a trustworthy display
            // selection rule, even identical repetitions are not reduced to a single owner.
            return AndroidWindowOwnerObservation::Unknown;
        }
        found = true;
        value = Some(parsed);
    }

    match value {
        None => AndroidWindowOwnerObservation::NotReported,
        Some(None) => AndroidWindowOwnerObservation::NoFocus,
        Some(Some(owner)) => AndroidWindowOwnerObservation::Observed(owner),
    }
}

fn parse_focus_value(value: &str) -> Option<Option<AndroidWindowOwner>> {
    let value = value.trim();
    if value == "null" {
        return Some(None);
    }
    let open = value.find('{')?;
    let close = value[open + 1..].find('}')? + open + 1;
    let fields = value[open + 1..close]
        .split_whitespace()
        .collect::<Vec<_>>();
    let user_index = fields.iter().position(|field| is_user_handle(field))?;
    let owner = fields.get(user_index + 1)?;
    parse_owner(owner).map(Some)
}

fn is_user_handle(value: &str) -> bool {
    value.strip_prefix('u').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn parse_owner(value: &str) -> Option<AndroidWindowOwner> {
    if value.len() > MAX_PACKAGE_BYTES + MAX_COMPONENT_BYTES + 1
        || value.chars().any(char::is_control)
    {
        return None;
    }
    let (package_name, component_name) = value.split_once('/')?;
    if !is_package_name(package_name)
        || component_name.is_empty()
        || component_name.len() > MAX_COMPONENT_BYTES
        || component_name
            .bytes()
            .any(|byte| !(byte.is_ascii_alphanumeric() || b"_.$-".contains(&byte)))
    {
        return None;
    }
    Some(AndroidWindowOwner {
        package_name: package_name.to_owned(),
        component_name: component_name.to_owned(),
    })
}

fn is_package_name(value: &str) -> bool {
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
