use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_LICENSE_FILE_BYTES: u64 = 1024 * 1024;
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    let root = arguments.next().map(PathBuf::from).ok_or_else(|| {
        "usage: collect-unified-cargo-licenses <repo-root> <output-dir> [darwin-target]".to_owned()
    })?;
    let output = arguments.next().map(PathBuf::from).ok_or_else(|| {
        "usage: collect-unified-cargo-licenses <repo-root> <output-dir> [darwin-target]".to_owned()
    })?;
    let target = arguments
        .next()
        .unwrap_or_else(|| format!("{}-apple-darwin", env::consts::ARCH).into());
    let target = target.to_str().ok_or("Invalid Darwin target")?;
    if !matches!(target, "x86_64-apple-darwin" | "aarch64-apple-darwin") {
        return Err(format!("Unsupported Darwin target: {target}"));
    }
    if arguments.next().is_some() {
        return Err(
            "usage: collect-unified-cargo-licenses <repo-root> <output-dir> [darwin-target]"
                .to_owned(),
        );
    }

    let root = fs::canonicalize(&root)
        .map_err(|error| format!("could not resolve repository root: {error}"))?;
    let output = if output.is_absolute() {
        output
    } else {
        env::current_dir()
            .map_err(|error| format!("could not resolve current directory: {error}"))?
            .join(output)
    };

    let metadata_output = run_cargo(
        &root,
        &[
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--filter-platform",
            target,
        ],
    )?;
    let metadata: Value = serde_json::from_str(&metadata_output)
        .map_err(|error| format!("could not parse cargo metadata output: {error}"))?;
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| "cargo metadata output has no packages array".to_owned())?;

    let tree_output = run_cargo(
        &root,
        &[
            "tree",
            "--locked",
            "--offline",
            "-p",
            "app-unified",
            "-p",
            "finder-uninstall-extension",
            "--target",
            target,
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ],
    )?;
    let mut active_packages = parse_active_packages(&tree_output);
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("missing workspace members")?;

    fs::create_dir_all(&output)
        .map_err(|error| format!("could not create {}: {error}", output.display()))?;
    let mut packages: Vec<&Value> = packages
        .iter()
        .filter(|package| {
            let Some(name) = field_text(package, "name") else {
                return false;
            };
            let Some(version) = field_text(package, "version") else {
                return false;
            };
            active_packages.remove(&(name.to_owned(), version.to_owned()))
                && !members.contains(&package["id"])
        })
        .collect();
    if !active_packages.is_empty() || packages.is_empty() {
        return Err(format!(
            "Dependency inventory mismatch for {target}: {active_packages:?}"
        ));
    }
    packages.sort_by(|left, right| {
        field_text(left, "name")
            .cmp(&field_text(right, "name"))
            .then_with(|| field_text(left, "version").cmp(&field_text(right, "version")))
    });

    let mut manifest = vec!["name\tversion\tspdx\trepository\tauthors\tlicense_files".to_owned()];
    let mut missing = Vec::new();
    for package in packages {
        let (entry, missing_license) = collect_package_licenses(&root, &output, package)?;
        manifest.push(entry);
        if let Some(missing_license) = missing_license {
            missing.push(missing_license);
        }
    }

    let manifest_path = output.join("manifest.tsv");
    fs::write(&manifest_path, format!("{}\n", manifest.join("\n")))
        .map_err(|error| format!("could not write {}: {error}", manifest_path.display()))?;
    if !missing.is_empty() {
        let missing_path = output.join("missing-license-files.txt");
        fs::write(&missing_path, format!("{}\n", missing.join("\n")))
            .map_err(|error| format!("could not write {}: {error}", missing_path.display()))?;
        eprintln!(
            "Local license files missing for {} Cargo packages; see missing-license-files.txt",
            missing.len()
        );
    }
    Ok(())
}

fn run_cargo(root: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("cargo")
        .args(arguments)
        .current_dir(root)
        .output()
        .map_err(|error| format!("could not run cargo {}: {error}", arguments.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "cargo {} failed ({}): {}",
            arguments.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| {
        format!(
            "cargo {} returned non-UTF-8 output: {error}",
            arguments.join(" ")
        )
    })
}

fn parse_active_packages(tree: &str) -> HashSet<(String, String)> {
    tree.lines()
        .filter_map(|line| {
            let (name, version) = line.trim().split_once(" v")?;
            let version = version.split_whitespace().next()?;
            Some((name.to_owned(), version.to_owned()))
        })
        .collect()
}

fn collect_package_licenses(
    root: &Path,
    output: &Path,
    package: &Value,
) -> Result<(String, Option<String>), String> {
    let name = required_field_text(package, "name")?;
    let version = required_field_text(package, "version")?;
    let manifest_path = PathBuf::from(required_field_text(package, "manifest_path")?);
    let source = manifest_path
        .parent()
        .ok_or_else(|| format!("Cargo package {name} has no manifest directory"))?;
    let source = fs::canonicalize(source)
        .map_err(|error| format!("could not resolve Cargo package {name} source: {error}"))?;
    let destination = output.join(format!("{name}-{version}"));
    let mut license_paths = direct_license_files(&source)?;

    if let Some(license_file) = field_text(package, "license_file") {
        let candidate = source.join(license_file);
        if let Some(candidate) = canonical_regular_file_inside(&source, &candidate)? {
            if !license_paths.contains(&candidate) {
                license_paths.push(candidate);
            }
        }
    }

    let pi_rust = field_text(package, "source").is_some_and(|source| {
        source.starts_with("git+https://github.com/bigfish1913/pi-rust?")
            && source.ends_with("#77d6bc3a551bcc14506c7904e4f447ca357d797f")
    }) || (source == root.join("vendor/pi-rust/rpi-cli") && version == "0.33.0");
    let fallback = if pi_rust && license_paths.is_empty() {
        Some((
            root.join("LICENSES/third-party/pi-rust-MIT.txt"),
            "LICENSE-MIT@pi-rust-0.33.0".to_owned(),
        ))
    } else {
        fallback_license(root, &name, &version, license_paths.is_empty())?
    };
    let has_crate_license = !license_paths.is_empty() || fallback.is_some();
    if name == "epaint_default_fonts" {
        license_paths.extend(font_license_files(&source.join("fonts"))?);
    }
    license_paths.sort();
    license_paths.dedup();

    if !license_paths.is_empty() {
        fs::create_dir(&destination)
            .map_err(|error| format!("could not create {}: {error}", destination.display()))?;
        for source_file in &license_paths {
            copy_license_file(&source, source_file, &destination)?;
        }
    }
    if let Some((fallback_path, _)) = &fallback {
        fs::create_dir_all(&destination)
            .map_err(|error| format!("could not create {}: {error}", destination.display()))?;
        fs::copy(fallback_path, destination.join("LICENSE-MIT"))
            .map_err(|error| format!("could not copy {}: {error}", fallback_path.display()))?;
    }

    let license_files = license_paths
        .iter()
        .map(|path| relative_path(&source, path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut license_files = license_files;
    if let Some((_, fallback_label)) = fallback {
        license_files.push(fallback_label.clone());
    }
    let authors = package
        .get("authors")
        .and_then(Value::as_array)
        .map(|authors| {
            authors
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let spdx = field_text(package, "license").unwrap_or("UNKNOWN");
    let repository = field_text(package, "repository").unwrap_or("");
    let entry = [
        name.clone(),
        version.clone(),
        spdx.to_owned(),
        repository.to_owned(),
        authors,
        license_files.join(","),
    ]
    .join("\t");
    let missing = (!has_crate_license).then(|| {
        format!(
            "{name} {version} ({})",
            field_text(package, "license").unwrap_or("None")
        )
    });
    Ok((entry, missing))
}

fn direct_license_files(source: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(source)
        .map_err(|error| format!("could not list {}: {error}", source.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("could not read {}: {error}", source.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("could not inspect {}: {error}", entry.path().display()))?;
        let upper_name = entry.file_name().to_string_lossy().to_uppercase();
        let is_license_file = ["LICENSE", "LICENCE", "COPYING", "NOTICE"]
            .iter()
            .any(|prefix| upper_name.starts_with(prefix));
        if !file_type.is_file() || !is_license_file {
            continue;
        }
        let path = entry.path();
        if fs::metadata(&path)
            .map_err(|error| format!("could not inspect {}: {error}", path.display()))?
            .len()
            <= MAX_LICENSE_FILE_BYTES
        {
            if let Some(path) = canonical_regular_file_inside(source, &path)? {
                paths.push(path);
            }
        }
    }
    paths.sort();
    Ok(paths)
}

fn font_license_files(fonts: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(fonts) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("could not list {}: {error}", fonts.display())),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("could not read {}: {error}", fonts.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("could not inspect {}: {error}", entry.path().display()))?;
        let path = entry.path();
        if file_type.is_file()
            && path.extension() == Some(OsStr::new("txt"))
            && fs::metadata(&path)
                .map_err(|error| format!("could not inspect {}: {error}", path.display()))?
                .len()
                <= MAX_LICENSE_FILE_BYTES
        {
            if let Some(path) = canonical_regular_file_inside(fonts, &path)? {
                paths.push(path);
            }
        }
    }
    paths.sort();
    Ok(paths)
}

fn fallback_license(
    root: &Path,
    name: &str,
    version: &str,
    no_discovered_files: bool,
) -> Result<Option<(PathBuf, String)>, String> {
    if !no_discovered_files {
        return Ok(None);
    }
    let manifest = root.join("LICENSES/third-party/cargo-missing-SOURCES.tsv");
    let text = fs::read_to_string(&manifest)
        .map_err(|error| format!("could not read {}: {error}", manifest.display()))?;
    for line in text.lines().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 7 || fields[0] != name || fields[1] != version {
            continue;
        }
        let relative = Path::new(fields[6]);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || (!fields[5].contains("upstream") && !fields[5].starts_with("SPDX "))
        {
            return Err(format!(
                "unsafe or unsupported license provenance for {name} {version}"
            ));
        }
        let source = root.join("LICENSES/third-party").join(relative);
        let canonical = fs::canonicalize(&source)
            .map_err(|error| format!("could not resolve license for {name} {version}: {error}"))?;
        let license_root = fs::canonicalize(root.join("LICENSES/third-party/cargo-missing"))
            .map_err(|error| format!("could not resolve cargo license directory: {error}"))?;
        if !canonical.starts_with(license_root)
            || !fs::metadata(&canonical)
                .map_err(|error| format!("could not inspect {}: {error}", canonical.display()))?
                .is_file()
        {
            return Err(format!(
                "license for {name} {version} escapes its source directory"
            ));
        }
        return Ok(Some((
            canonical,
            format!("{}@{} ({})", fields[3], version, fields[5]),
        )));
    }
    Ok(None)
}

fn canonical_regular_file_inside(root: &Path, path: &Path) -> Result<Option<PathBuf>, String> {
    let canonical = match fs::canonicalize(path) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("could not resolve {}: {error}", path.display())),
    };
    if canonical.starts_with(root)
        && fs::metadata(&canonical)
            .map_err(|error| format!("could not inspect {}: {error}", canonical.display()))?
            .is_file()
    {
        Ok(Some(canonical))
    } else {
        Ok(None)
    }
}

fn copy_license_file(source: &Path, source_file: &Path, destination: &Path) -> Result<(), String> {
    let relative = source_file
        .strip_prefix(source)
        .map_err(|error| format!("license file is outside package source: {error}"))?;
    let target = destination.join(relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    fs::copy(source_file, &target)
        .map_err(|error| format!("could not copy {}: {error}", source_file.display()))?;
    Ok(())
}

fn relative_path(root: &Path, path: &Path) -> Result<String, String> {
    path.strip_prefix(root)
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|error| format!("license file is outside package source: {error}"))
}

fn field_text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

fn required_field_text(value: &Value, name: &str) -> Result<String, String> {
    field_text(value, name)
        .map(str::to_owned)
        .ok_or_else(|| format!("cargo metadata package is missing {name}"))
}

#[cfg(test)]
mod provenance_tests {
    use super::*;

    #[test]
    fn every_previous_darwin_gap_has_version_pinned_provenance_and_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source =
            fs::read_to_string(root.join("LICENSES/third-party/cargo-missing-SOURCES.tsv"))
                .unwrap();
        let rows = source.lines().skip(1).collect::<Vec<_>>();
        assert!(rows.len() >= 83);
        for row in rows {
            let columns = row.split('\t').collect::<Vec<_>>();
            assert_eq!(columns.len(), 7);
            assert!(!columns[0].is_empty() && !columns[1].is_empty());
            assert!(!columns[2].is_empty() && !columns[3].is_empty());
            assert!(!columns[5].is_empty());
            if !columns[5].starts_with("SPDX ") {
                assert!(!columns[4].is_empty());
            }
            let file = root.join("LICENSES/third-party").join(columns[6]);
            assert!(
                file.is_file(),
                "{} {} missing {}",
                columns[0],
                columns[1],
                file.display()
            );
            assert!(fs::metadata(&file).unwrap().len() > 500);
        }
    }
}
