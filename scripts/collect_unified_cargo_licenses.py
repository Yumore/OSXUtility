#!/usr/bin/env python3
"""Copy license files for the macOS unified binary's Cargo dependency graph."""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

EGUI_CRATES = {
    "ecolor", "eframe", "egui", "egui-winit", "egui_glow", "emath",
    "epaint", "epaint_default_fonts",
}
OBJC2_MIT_FALLBACKS = {
    ("block2", "0.6.2"),
    ("objc2-app-kit", "0.3.2"),
    ("objc2-uniform-type-identifiers", "0.3.2"),
}


def main() -> int:
    root = Path(sys.argv[1]).resolve()
    output = Path(sys.argv[2]).resolve()
    metadata = json.loads(
        subprocess.check_output(
            [
                "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
                "--filter-platform", "x86_64-apple-darwin",
            ],
            cwd=root,
        )
    )
    tree = subprocess.check_output(
        [
            "cargo", "tree", "--locked", "--offline", "-p", "app-unified",
            "--target", "x86_64-apple-darwin", "--edges", "normal,build",
            "--prefix", "none", "--format", "{p}",
        ],
        cwd=root,
        text=True,
    )
    active = {
        match.groups()
        for line in tree.splitlines()
        if (match := re.match(r"([^ ]+) v([^ ]+)", line))
    }

    output.mkdir(parents=True, exist_ok=True)
    lines = ["name\tversion\tspdx\trepository\tauthors\tlicense_files"]
    missing = []
    for package in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
        if (package["name"], package["version"]) not in active:
            continue
        if not (package.get("source") or "").startswith("registry+"):
            continue
        source = Path(package["manifest_path"]).parent
        destination = output / f'{package["name"]}-{package["version"]}'
        license_paths = []
        for path in source.iterdir():
            if path.is_file() and not path.is_symlink() and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")):
                if path.stat().st_size <= 1024 * 1024:
                    license_paths.append(path)
        license_file = package.get("license_file")
        if license_file:
            path = source / license_file
            if path.is_file() and path.resolve().is_relative_to(source.resolve()) and path not in license_paths:
                license_paths.append(path)
        fallback_license = None
        fallback_license_label = None
        if package["name"] in EGUI_CRATES and package["version"] == "0.33.3" and not license_paths:
            fallback_license = root / "LICENSES" / "third-party" / "egui-0.33.3-MIT.txt"
            if not fallback_license.is_file():
                raise FileNotFoundError(fallback_license)
            fallback_license_label = "LICENSE-MIT@egui-0.33.3"
        elif (package["name"], package["version"]) in OBJC2_MIT_FALLBACKS and not license_paths:
            fallback_license = root / "LICENSES" / "third-party" / "objc2-MIT.txt"
            if not fallback_license.is_file():
                raise FileNotFoundError(fallback_license)
            fallback_license_label = "LICENSE-MIT@objc2-0.3.2"
        has_crate_license = bool(license_paths) or fallback_license is not None
        if package["name"] == "epaint_default_fonts":
            for path in sorted((source / "fonts").glob("*.txt")):
                if path.is_file() and not path.is_symlink() and path.stat().st_size <= 1024 * 1024:
                    license_paths.append(path)
        if license_paths:
            destination.mkdir()
            for path in license_paths:
                target = destination / path.resolve().relative_to(source.resolve())
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, target)
        if fallback_license:
            destination.mkdir(exist_ok=True)
            shutil.copy2(fallback_license, destination / "LICENSE-MIT")
        if not has_crate_license:
            missing.append(f'{package["name"]} {package["version"]} ({package.get("license")})')
        lines.append(
            "\t".join(
                [
                    package["name"], package["version"], package.get("license") or "UNKNOWN",
                    package.get("repository") or "", ", ".join(package.get("authors") or []),
                    ",".join(
                        [str(path.resolve().relative_to(source.resolve())) for path in license_paths]
                        + ([fallback_license_label] if fallback_license_label else [])
                    ),
                ]
            )
        )
    (output / "manifest.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")
    if missing:
        (output / "missing-license-files.txt").write_text("\n".join(missing) + "\n", encoding="utf-8")
        print(f"Local license files missing for {len(missing)} Cargo packages; see missing-license-files.txt", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
