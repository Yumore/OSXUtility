"""Hydrate and check the LFS trees copied by copy_runtime_modules."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess


TREES = ("runtimes/clamAv", "runtimes/winget", "runtimes/myFonts")
INCLUDE = ",".join(f"{tree}/**" for tree in TREES)
REQUIRED = {
    "runtimes/clamAv/clamscan.exe",
    "runtimes/clamAv/freshclam.exe",
    "runtimes/winget/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle",
}


def verify_file(entry):
    path = Path(entry["name"])
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        raise ValueError(f"Missing or invalid Windows runtime file: {path}")
    with path.open("rb") as stream:
        header = stream.read(64)
        if header.startswith(b"version https://git-lfs.github.com/spec/"):
            raise ValueError(f"Unresolved Git LFS pointer: {path}")
        if entry["size"] != path.stat().st_size or entry["oid_type"] != "sha256":
            raise ValueError(f"Invalid LFS size or hash type: {path}")
        stream.seek(0)
        if hashlib.file_digest(stream, "sha256").hexdigest() != entry["oid"]:
            raise ValueError(f"Git LFS SHA-256 mismatch: {path}")
        if path.suffix.lower() in (".exe", ".dll"):
            stream.seek(int.from_bytes(header[60:64], "little"))
            if header[:2] != b"MZ" or stream.read(4) != b"PE\0\0":
                raise ValueError(f"Invalid PE runtime: {path}")
        if path.suffix.lower() in (".msixbundle", ".appx") and header[:4] != b"PK\x03\x04":
            raise ValueError(f"Invalid Windows package: {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pull", action="store_true")
    if parser.parse_args().pull:
        subprocess.run(["git", "lfs", "pull", "--include=" + INCLUDE, "--exclude=", "origin"], check=True)
    records = subprocess.check_output(
        ["git", "lfs", "ls-files", "--json", "--include=" + INCLUDE, "--exclude=", "HEAD"]
    )
    files = json.loads(records)["files"]
    missing = REQUIRED.difference(entry["name"] for entry in files)
    if missing:
        raise ValueError(f"Missing required LFS entries in HEAD: {sorted(missing)}")
    for entry in files:
        verify_file(entry)
    print(f"Verified {len(files)} Windows LFS files against HEAD.")


if __name__ == "__main__":
    main()
