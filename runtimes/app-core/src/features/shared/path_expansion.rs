/// Expands Windows `%NAME%` environment tokens without invoking a shell.
/// Unknown or unterminated tokens are preserved for the caller's normal path validation.
pub fn expand_windows_environment_variables(path: &str) -> String {
    #[cfg(windows)]
    {
        let mut expanded = String::with_capacity(path.len());
        let mut remainder = path;
        while let Some(open) = remainder.find('%') {
            expanded.push_str(&remainder[..open]);
            let after_open = &remainder[open + 1..];
            let Some(close) = after_open.find('%') else {
                expanded.push_str(&remainder[open..]);
                return expanded;
            };
            let variable = &after_open[..close];
            if variable.is_empty() {
                expanded.push('%');
                remainder = after_open;
                continue;
            }
            if let Some(value) = std::env::var_os(variable) {
                expanded.push_str(&value.to_string_lossy());
            } else {
                expanded.push_str(&remainder[open..open + close + 2]);
            }
            remainder = &after_open[close + 1..];
        }
        expanded.push_str(remainder);
        expanded
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}
