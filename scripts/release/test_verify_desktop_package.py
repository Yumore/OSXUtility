"""Negative controls for the packaged GUI smoke gate."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from verify_desktop_package import smoke_gui, validate_smoke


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

    @patch.dict("os.environ", {}, clear=False)
    def test_exit_and_panic_override_success_markers(self):
        os.environ.pop("OSXUTILITY_TEST_MESA", None)
        for status, diagnostic in ((1, ""), (0, "thread 'worker' panicked at a.rs:10")):
            def run(command, **kwargs):
                for line in self.complete:
                    kwargs["stdout"].write(f"OSXUTILITY_SMOKE {line}\n".encode())
                kwargs["stdout"].write(diagnostic.encode())
                return subprocess.CompletedProcess(command, status)

            with tempfile.TemporaryDirectory() as folder, patch("subprocess.run", run):
                with self.assertRaises(RuntimeError):
                    smoke_gui(Path("test-app"), Path(folder))
                self.assertTrue((Path(folder) / "gui-smoke.log").is_file())


if __name__ == "__main__":
    unittest.main()
