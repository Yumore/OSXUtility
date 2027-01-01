"""Verify a desktop archive on its native runner (Python 3.12+)."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile


def required(path):
    if not path.is_file() or path.is_symlink() or path.stat().st_size == 0:
        raise ValueError(f"Missing or empty file: {path}")
    return path


def sha256(path):
    with required(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_inventory(root, report):
    names = []
    for path in root.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"Unexpected link: {path}")
        if not path.is_file():
            continue
        name = path.relative_to(root).as_posix()
        if set(name.lower().split("/")) & {"backups", "quarantine", "reports", "users", "home"}:
            raise ValueError(f"Local data in package: {name}")
        with path.open("rb") as stream:
            if stream.read(64).startswith(b"version https://git-lfs.github.com/spec/"):
                raise ValueError(f"Unresolved LFS file: {name}")
        names.append(name)
    report.write_text("\n".join(sorted(names)) + "\n", encoding="utf-8")


def check_yara(resources):
    database = resources / "databases/yaraX"
    active = required(database / "ActiveVersion.txt").read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"[a-fA-F0-9]{40}-\d+\.\d+\.\d+", active):
        raise ValueError("Invalid YARA-X version")
    version = database / "versions" / active
    manifest = json.loads(required(version / "RuleDatabaseManifest.json").read_bytes())
    required(version / "LICENSE")
    if sha256(version / "yara-rules.yarc") != manifest["CompiledRulesSha256"].lower():
        raise ValueError("Packaged YARA-X database hash mismatch")


def check_macos(root, target, arch):
    app, = root.glob("*.app")
    contents = app / "Contents"
    resources = contents / "Resources"
    required(resources / "AppIcon.icns")
    required(resources / "Licenses/crates" / target / "manifest.tsv")
    if (resources / "LOCAL-PREVIEW-ONLY.txt").exists() or list(resources.rglob("missing-license-files.txt")):
        raise ValueError("Incomplete license package")
    check_yara(resources)
    main = contents / "MacOS/osxutility-unified"
    for binary in (
        main,
        contents / "Library/LoginItems/OSXUtilityMenuBarAgent.app/Contents/MacOS/OSXUtilityMenuBarAgent",
        contents / "PlugIns/OSXUtilityFinderExtension.appex/Contents/MacOS/OSXUtilityFinderExtension",
    ):
        subprocess.run(["plutil", "-lint", binary.parents[1] / "Info.plist"], check=True)
        subprocess.run(["lipo", required(binary), "-verify_arch", "arm64" if arch == "aarch64" else arch], check=True)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
    return main


def check_linux(root, arch):
    app = root / "opt/osxutility"
    required(app / "share/applications/osxutility.desktop")
    required(app / "share/icons/hicolor/256x256/apps/osxutility.png")
    required(app / "share/doc/osxutility/ThirdPartyNotices.md")
    check_yara(app / "share/osxutility")
    main = required(app / "bin/osxutility-unified")
    with main.open("rb") as stream:
        header = stream.read(20)
    machine = {"x86_64": 62, "aarch64": 183}[arch]
    if header[:6] != b"\x7fELF\x02\x01" or int.from_bytes(header[18:20], "little") != machine:
        raise ValueError(f"Expected Linux ELF64 {arch}")
    return main


def check_windows(root):
    required(root / "Sha256Sums.txt")
    required(root / "runtimes/clamAv/clamscan.exe")
    required(root / "runtimes/winget/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle")
    check_yara(root)
    main = root / "AntiDefender.exe"
    for binary in (main, root / "antidefender-cli.exe"):
        with required(binary).open("rb") as stream:
            header = stream.read(64)
            stream.seek(int.from_bytes(header[60:64], "little"))
            if header[:2] != b"MZ" or stream.read(6) != b"PE\0\0\x64\x86":
                raise ValueError(f"Expected Windows x64 PE: {binary}")
    return main


def validate_smoke(lines):
    stages = ("Overview", "Scan", "Hosts", "Inputs", "Preview")
    if len(lines) != len(stages) + 1 or lines[-1] != "zip-roundtrip 32":
        raise ValueError(f"Incomplete GUI smoke run: {lines}")
    digests = set()
    for stage, line in zip(stages, lines):
        match = re.fullmatch(rf"{stage} ([0-9]+)x([0-9]+) ([0-9a-f]{{64}})", line)
        if not match or int(match[1]) < 640 or int(match[2]) < 400:
            raise ValueError(f"Invalid GUI frame for {stage}: {line}")
        if match[3] in digests:
            raise ValueError(f"Unchanged GUI frame at {stage}")
        digests.add(match[3])


def gui_environment(main):
    env = os.environ.copy()
    if os.name == "nt" and "OSXUTILITY_TEST_MESA" in env:
        # Only the disposable extraction gets software OpenGL, after inventory and --version.
        mesa = Path(env["OSXUTILITY_TEST_MESA"])
        required(mesa / "opengl32.dll")
        for dll in mesa.glob("*.dll"):
            with required(dll).open("rb") as source, (main.parent / dll.name).open("xb") as dest:
                shutil.copyfileobj(source, dest)
        env["GALLIUM_DRIVER"] = "llvmpipe"
    return env


def smoke_gui(main, report, environment):
    env = environment.copy()
    with tempfile.TemporaryDirectory() as temp:
        env.update(TMPDIR=temp, TMP=temp, TEMP=temp)
        with (report / "gui-smoke.log").open("wb") as log:
            result = subprocess.run([main, "--internal-gui-smoke"], cwd=temp, env=env,
                                    stdout=log, stderr=subprocess.STDOUT, timeout=120)
    output = (report / "gui-smoke.log").read_text(encoding="utf-8", errors="replace")
    lines = [line.removeprefix("OSXUTILITY_SMOKE ") for line in output.splitlines()
             if line.startswith("OSXUTILITY_SMOKE ")]
    if result.returncode or "panicked at" in output or "GUI smoke failed" in output:
        raise RuntimeError(f"GUI smoke failed ({result.returncode}): {output[-1500:]}")
    validate_smoke(lines)
    for line in lines:
        print(f"GUI smoke: {line}")


E2E_STEPS = (
    "Cleanup EmptyFolders ScanPath Scan ReviewTrash CancelTrash ReviewTrash ConfirmTrash "
    "LargeFiles ScanLarge ReviewLarge CancelLarge ReviewLarge ConfirmLarge "
    "Hosts InspectHosts PreviewHosts ReviewHosts CancelHosts ReviewHosts ConfirmHosts "
    "OpenBackups RefreshBackups PreviewRestore ReviewRestore CancelRestore ReviewRestore "
    "ConfirmRestore CreateBackup PreviewManual ReviewDelete CancelDelete ReviewDelete "
    "ConfirmDelete CloseBackups Archives CompressTab "
    "InputPath PreviewInput Create CancelCreate Create ConfirmCreate ExtractTab "
    "ZipPath PreviewZip Extract ConfirmExtract"
).split()
E2E_BACKENDS = {"macos": "AppKit", "windows": "SendInput", "linux": "XTest"}


HOSTS_ORIGINAL = b"# isolated fixture\r\n127.0.0.1 keep.test\r\n"
HOSTS_UPDATED = HOSTS_ORIGINAL + (
    b"# AntiDefender Hosts begin\r\n192.0.2.42 fixture.test\r\n# AntiDefender Hosts end\r\n"
)


def system_hosts_digest():
    path = (Path(os.environ["SystemRoot"]) / "System32/drivers/etc/hosts"
            if os.name == "nt" else Path("/etc/hosts"))
    return hashlib.sha256(path.read_bytes()).digest()


def large_fixture(path, sample):
    with path.open("xb") as stream:
        stream.write(sample)
        stream.seek(100 * 1024 * 1024 - len(sample))
        stream.write(sample)
    return sha256(path)


def validate_mutations(root, sample, large_hash):
    case, isolated = root / "case", root / "isolated"
    for folder in (case, isolated, isolated / "trash", isolated / "trash/empty"):
        if not folder.is_dir() or folder.is_symlink() or folder.is_junction():
            raise ValueError(f"Invalid isolation directory: {folder.name}")
    if {item.name for item in case.iterdir()} != {"keep"} or required(case / "keep").read_bytes() != sample:
        raise ValueError("Unexpected cleanup result or modified sentinel")
    trash = isolated / "trash"
    if {item.name for item in trash.iterdir()} != {"empty", "large.bin"} or sha256(trash / "large.bin") != large_hash:
        raise ValueError("Unexpected trash contents or modified large file")
    if list((trash / "empty").iterdir()):
        raise ValueError("Moved folder was not empty")
    if {item.name for item in isolated.iterdir()} != {"hosts", "backups", "trash"}:
        raise ValueError("Unexpected backup, staging or fingerprint state")
    if required(isolated / "hosts").read_bytes() != HOSTS_ORIGINAL:
        raise ValueError("Restore did not preserve the original Hosts bytes")
    backups = isolated / "backups"
    if backups.is_symlink() or backups.is_junction() or not backups.is_dir():
        raise ValueError("Invalid backup directory")
    remaining = {"update": HOSTS_ORIGINAL, "restore": HOSTS_UPDATED}
    for path in backups.iterdir():
        match = re.fullmatch(r"hosts-[0-9]{16,22}-(update|restore)-([0-9a-f]{64})\.bak", path.name)
        if (not match or sha256(path) != match[2]
                or path.read_bytes() != remaining.pop(match[1], None)):
            raise ValueError("Unexpected or corrupt Hosts backup")
    if remaining:
        raise ValueError("Missing Hosts backup")


def validate_interactions(output, platform, root, sample, large_hash):
    events = [line.removeprefix("OSXUTILITY_E2E ") for line in output.splitlines()
              if line.startswith("OSXUTILITY_E2E ")]
    expected = E2E_STEPS + [f"{E2E_BACKENDS[platform]} {len(E2E_STEPS)} 3"]
    if events != expected or "panicked at" in output or "GUI E2E failed" in output:
        raise ValueError(f"Invalid native input or incomplete business flow: {events}")
    validate_mutations(root, sample, large_hash)
    if required(root / "file").read_bytes() != sample:
        raise ValueError("Input file changed")
    with zipfile.ZipFile(required(root / "file.zip")) as archive:
        if archive.namelist() != ["file"] or archive.read("file") != sample:
            raise ValueError("Unexpected ZIP contents")
    extracted = root / "file (1)/file"
    if extracted.parent.is_symlink() or required(extracted).read_bytes() != sample:
        raise ValueError("Unexpected extracted file")


def reject_existing_backup(main, root, env, sample):
    folder = root / "isolated/backups"
    folder.mkdir()
    backup = folder / "hosts-1700000000000000000-manual-{}.bak".format(hashlib.sha256(sample).hexdigest())
    with backup.open("xb") as stream:
        stream.write(sample)
    rejected = subprocess.run([main, "--internal-gui-e2e"], cwd=root, env=env,
                              capture_output=True, timeout=30)
    if (rejected.returncode != 1 or b"expected fresh E2E fixture: isolated/backups" not in rejected.stderr
            or required(backup).read_bytes() != sample or required(root / "isolated/hosts").read_bytes() != HOSTS_ORIGINAL):
        raise RuntimeError("Packaged application did not safely reject an existing backup")
    backup.unlink()
    folder.rmdir()


def interact_gui(main, report, platform, environment):
    log = report / "gui-e2e.log"
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        (root / "case/empty").mkdir(parents=True)
        sample = os.urandom(32)
        (root / "file").write_bytes(sample)
        (root / "case/keep").write_bytes(sample)
        large_hash = large_fixture(root / "case/large.bin", sample)
        (root / "isolated/trash").mkdir(parents=True)
        (root / "isolated/hosts").write_bytes(HOSTS_ORIGINAL)
        env = dict(environment, OSXUTILITY_E2E_DIR=str(root), TMPDIR=temp, TMP=temp, TEMP=temp)
        before = system_hosts_digest()
        try:
            reject_existing_backup(main, root, env, sample)
            with log.open("wb") as stream:
                stream.write(b"Isolation guard passed: existing backup rejected before startup.\n")
                stream.flush()
                result = subprocess.run([main, "--internal-gui-e2e"], cwd=root, env=env,
                                        stdout=stream, stderr=subprocess.STDOUT, timeout=120)
        finally:
            if system_hosts_digest() != before:
                raise RuntimeError("System Hosts changed during isolated GUI verification")
        output = log.read_text(encoding="utf-8", errors="replace")
        if result.returncode:
            raise RuntimeError(f"GUI E2E failed ({result.returncode}): {output[-1500:]}")
        validate_interactions(output, platform, root, sample, large_hash)
        with log.open("a", encoding="utf-8") as stream:
            stream.write("Independent check passed: isolated trash, Hosts backups and restore, unchanged system Hosts, ZIP and extraction.\n")
    print(f"GUI E2E passed with {E2E_BACKENDS[platform]} on {platform}")


def verify(package, target, root, report):
    arch, _, system, *_ = target.split("-")
    platform = {"darwin": "macos", "linux": "linux", "windows": "windows"}[system]
    checksum = f"{sha256(package)}  {package.name}"
    print(checksum)
    (report / "SHA256SUMS").write_text(checksum + "\n", encoding="utf-8")
    if platform == "macos":
        subprocess.run(["ditto", "-x", "-k", package, root], check=True)
        main = check_macos(root, target, arch)
    elif platform == "linux":
        with tarfile.open(package, "r:gz") as archive:
            archive.extractall(root, filter="data")
        main = check_linux(root, arch)
    else:
        with zipfile.ZipFile(package) as archive:
            archive.extractall(root)
        main = check_windows(root)
    check_inventory(root, report / "files.txt")
    result = subprocess.run([main, "--version"], cwd=root, check=True, timeout=30,
                            capture_output=True, text=True)
    version = result.stdout.strip()
    if not re.fullmatch(rf"OSXUtility \S+ {platform} {arch}", version):
        raise ValueError(f"Unexpected startup result: {version!r}")
    print(version)
    (report / "startup.txt").write_text(version + "\n", encoding="utf-8")
    environment = gui_environment(main)
    smoke_gui(main, report, environment)
    interact_gui(main, report, platform, environment)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target")
    parser.add_argument("package_glob")
    parser.add_argument("--report", type=Path, default=Path("verification"))
    args = parser.parse_args()
    package, = Path.cwd().glob(args.package_glob)
    args.report.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        verify(package, args.target, Path(temp), args.report)


if __name__ == "__main__":
    main()
