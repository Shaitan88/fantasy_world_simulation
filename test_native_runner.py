"""Regression tests for the acceptance harness, independent of Rust and Cargo."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile
from run_native_checks import Runner


class RunnerTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "rust" / "tests").mkdir(parents=True)
        self.r = Runner(self.root, self.root / "logs" / "sample")

    def child(self, name, code, **kwargs):
        return self.r.run(name, [sys.executable, "-c", code], **kwargs)

    def test_real_exit_zero(self):
        self.assertTrue(self.child("ok", "print('real stdout')"))
        self.assertEqual(self.r.steps[-1]["exit_code"], 0)
        self.assertEqual(self.r.steps[-1]["status"], "PASS")
        self.assertEqual((self.r.log_dir / "ok.stdout.log").read_text().strip(), "real stdout")

    def test_real_nonzero_even_with_success_text(self):
        self.assertFalse(self.child("bad", "print('OK'); raise SystemExit(7)"))
        self.assertEqual(self.r.steps[-1]["exit_code"], 7)
        self.assertEqual(self.r.steps[-1]["status"], "FAIL")

    def test_optional_failure_does_not_fail_run(self):
        self.assertFalse(self.child("advisory", "raise SystemExit(4)", required=False))
        self.assertEqual(self.r.steps[-1]["status"], "ADVISORY")
        self.assertEqual(self.r.finish(True), 0)

    def test_timeout_and_archive(self):
        self.assertFalse(self.child("slow", "import time; time.sleep(20)", timeout=.2))
        self.assertEqual(self.r.steps[-1]["status"], "TIMEOUT")
        self.assertEqual(self.r.finish(True), 1)
        with zipfile.ZipFile(self.r.log_dir.parent / "native-check-sample.zip") as z:
            self.assertIsNone(z.testzip())
            self.assertFalse(json.loads(z.read("results.json"))["success"])

    def test_failed_build_skips_suite(self):
        fake = self.root / "fake.py"
        fake.write_text("raise SystemExit(101)", encoding="utf-8")
        self.assertFalse(self.r.test_suites([sys.executable, str(fake)], "suite"))
        self.assertEqual([x["status"] for x in self.r.steps], ["FAIL", "SKIP"])
        self.assertEqual(self.r.steps[0]["exit_code"], 101)

    def test_successful_build_dispatches_all_suites(self):
        fake = self.root / "fake.py"
        fake.write_text("import sys; print(sys.argv[1:])", encoding="utf-8")
        for n in ("one", "two"):
            (self.r.crate / "tests" / (n+".rs")).touch()
        self.assertTrue(self.r.test_suites([sys.executable, str(fake)], "suite"))
        self.assertEqual([x["name"] for x in self.r.steps],
            ["suite-build", "suite-unit", "suite-one", "suite-two", "suite-doc"])
        self.assertTrue(all(x["exit_code"] == 0 for x in self.r.steps))

    def test_interrupt_never_reports_pass(self):
        self.assertTrue(self.child("ok", "pass"))
        self.assertEqual(self.r.finish(False), 1)

    def test_missing_executable(self):
        self.assertFalse(self.r.run("missing", [str(self.root / "not_here")]))
        self.assertIsNone(self.r.steps[-1]["exit_code"])
        self.assertEqual(self.r.steps[-1]["status"], "FAIL")


if __name__ == "__main__":
    unittest.main()
