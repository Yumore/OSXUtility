use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let require = |relative: &str| {
        let path = root.join(relative);
        println!("cargo:rerun-if-changed={}", path.display());
        assert!(path.is_file(), "Missing desktop resource: {relative}");
    };
    for size in [16, 32, 128, 256, 512] {
        for suffix in ["", "@2x"] {
            require(&format!(
                "assets/AppIcon.iconset/icon_{size}x{size}{suffix}.png"
            ));
        }
    }
    for locale in [
        "en", "it", "es", "fr", "de", "pt", "ja", "ko", "zh-Hans", "zh-Hant",
    ] {
        require(&format!(
            "assets/locales/{locale}.lproj/Localizable.strings"
        ));
    }
    require("LICENSES/Machunt-LICENSE.txt");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_directory = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("Cargo must provide CARGO_MANIFEST_DIR"),
    );
    let icon = manifest_directory.join("../../assets/AntiDefenderIcon.ico");
    let icon = icon
        .canonicalize()
        .expect("AntiDefender application icon is missing");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-env-changed=WINDRES");

    let output_directory =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must provide OUT_DIR"));
    let resource_script = output_directory.join("antidefender-icon.rc");
    let resource_object = output_directory.join("antidefender-icon.o");
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    fs::write(&resource_script, format!("1 ICON \"{icon_path}\"\n"))
        .expect("Failed to write the AntiDefender icon resource script");

    let windres = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
    let output = Command::new(windres)
        .args(["-i"])
        .arg(&resource_script)
        .args(["-o"])
        .arg(&resource_object)
        .args(["-O", "coff"])
        .output()
        .expect("Failed to start MinGW windres; ensure MinGW-w64 is on PATH");
    if !output.status.success() {
        panic!(
            "windres failed to embed the AntiDefender icon: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    println!("cargo:rustc-link-arg={}", resource_object.display());
}
