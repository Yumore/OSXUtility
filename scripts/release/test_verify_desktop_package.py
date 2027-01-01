"""Negative controls for the packaged GUI smoke gate."""

import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest
import zipfile
from unittest.mock import patch

from verify_desktop_package import (
    E2E_STEPS, HOSTS_ORIGINAL, HOSTS_UPDATED, interact_gui, sha256, smoke_gui,
    validate_interactions, validate_smoke,
)


class SmokeGateTests(unittest.TestCase):
    def setUp(self):
        stages = ("Overview", "Scan", "Hosts", "Inputs", "Preview")
        self.frames = [f"{stage} 1120x720 {n:064x}" for n, stage in enumerate(stages)]
        self.complete = self.frames + ["zip-roundtrip 32"]

    def test_complete(self):
        validate_smoke(self.complete)

    def test_partial_or_unexpected_sequence(self):
        for lines in ([], self.frames, self.complete[1:], self.complete[::-1],
                      self.frames + ["zip-roundtrip 0"], self.complete * 2):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                validate_smoke(lines)

    def test_invalid_or_repeated_pixels(self):
        for frame in ("Overview 1x1 " + "a" * 64, "Overview 1120x720 invalid",
                      self.frames[1].replace("Scan", "Overview")):
            with self.subTest(frame=frame), self.assertRaises(ValueError):
                validate_smoke([frame] + self.complete[1:])

    def test_exit_and_panic_override_success_markers(self):
        for status, diagnostic in ((1, ""), (0, "thread 'worker' panicked at a.rs:10")):
            def run(command, **kwargs):
                for line in self.complete:
                    kwargs["stdout"].write(f"OSXUTILITY_SMOKE {line}\n".encode())
                kwargs["stdout"].write(diagnostic.encode())
                return subprocess.CompletedProcess(command, status)

            with tempfile.TemporaryDirectory() as folder, patch("subprocess.run", run):
                with self.assertRaises(RuntimeError):
                    smoke_gui(Path("test-app"), Path(folder), {})
                self.assertTrue((Path(folder) / "gui-smoke.log").is_file())


class NativeInputTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.sample = bytes(range(32))
        (self.root / "case").mkdir()
        (self.root / "case/keep").write_bytes(self.sample)
        (self.root / "isolated/trash/empty").mkdir(parents=True)
        moved = self.root / "isolated/trash/large.bin"
        moved.write_bytes(self.sample)
        self.large_hash = sha256(moved)
        (self.root / "isolated/hosts").write_bytes(HOSTS_ORIGINAL)
        (self.root / "isolated/backups").mkdir()
        self.backups = []
        for kind, data in (("update", HOSTS_ORIGINAL), ("restore", HOSTS_UPDATED)):
            name = f"isolated/backups/hosts-1700000000000000000-{kind}-{hashlib.sha256(data).hexdigest()}.bak"
            self.backups.append(name)
            (self.root / name).write_bytes(data)
        (self.root / "file (1)").mkdir()
        (self.root / "file").write_bytes(self.sample)
        (self.root / "file (1)/file").write_bytes(self.sample)
        with zipfile.ZipFile(self.root / "file.zip", "w") as archive:
            archive.writestr("file", self.sample)
        self.trace = "\n".join(f"OSXUTILITY_E2E {step}" for step in E2E_STEPS + [f"XTest {len(E2E_STEPS)} 3"])

    def test_real_flow_required(self):
        validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)
        for output in (self.trace.replace("CancelCreate", "Create"), self.trace[:-1] + "0",
                       self.trace.replace("XTest", "AppKit"), self.trace + "\nthread panicked at test"):
            with self.subTest(output=output), self.assertRaises(ValueError):
                validate_interactions(output, "linux", self.root, self.sample, self.large_hash)

    def test_reject_modified_files_even_with_complete_trace(self):
        for name in ("file", "file (1)/file", "file.zip", "case/keep", "isolated/hosts",
                     *self.backups, "isolated/trash/large.bin"):
            path = self.root / name
            original = path.read_bytes()
            path.write_bytes(b"wrong data")
            with self.subTest(name=name), self.assertRaises((ValueError, zipfile.BadZipFile)):
                validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)
            path.write_bytes(original)
        (self.root / "case/empty").mkdir()
        with self.assertRaises(ValueError):
            validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)

    def test_reject_missing_wrong_kind_or_duplicate_backup(self):
        original = self.root / self.backups[0]
        for replacement in ("-manual-", "-restore-", "-unknown-"):
            renamed = original.with_name(original.name.replace("-update-", replacement))
            original.rename(renamed)
            with self.assertRaises(ValueError):
                validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)
            renamed.rename(original)
        original.unlink()
        with self.assertRaises(ValueError):
            validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)

    def test_reject_missing_cancel_or_confirmation(self):
        for event in ("CancelRestore", "ConfirmRestore", "CancelDelete", "ConfirmDelete", "CreateBackup"):
            with self.subTest(event=event), self.assertRaises(ValueError):
                validate_interactions(self.trace.replace(event, "RefreshBackups"),
                                      "linux", self.root, self.sample, self.large_hash)

    def test_reject_residual_state_or_missing_trash(self):
        for name in ("isolated/fingerprint", "isolated/trash/empty/unexpected"):
            path = self.root / name
            path.touch()
            with self.assertRaises(ValueError):
                validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)
            path.unlink()
        (self.root / "isolated/trash/empty").rmdir()
        with self.assertRaises(ValueError):
            validate_interactions(self.trace, "linux", self.root, self.sample, self.large_hash)

    def test_system_hosts_guard_also_runs_on_timeout(self):
        with patch("verify_desktop_package.system_hosts_digest", side_effect=[b"a", b"b"]), \
                patch("subprocess.run", side_effect=subprocess.TimeoutExpired("app", 120)):
            with self.assertRaisesRegex(RuntimeError, "System Hosts changed"):
                interact_gui(Path("app"), self.root, "linux", {})


if __name__ == "__main__":
    unittest.main()
