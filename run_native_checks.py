"""Engine 2.0 v0.7.8 acceptance runner r3; Python stdlib only.

Use real subprocess return codes, not log-text inference. No source edits,
installations, or network dependencies. Windows and POSIX process cleanup.
"""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import sys
import time
import zipfile


class Runner:
    def __init__(self, root, log_dir, build_timeout=300, test_timeout=120):
        self.root = Path(root)
        self.crate = self.root / "rust"
        self.log_dir = Path(log_dir)
        self.log_dir.mkdir(parents=True, exist_ok=False)
        self.build_timeout = build_timeout
        self.test_timeout = test_timeout
        self.steps = []
        self.active = None
        self.env = dict(os.environ, RUST_BACKTRACE="1", CARGO_TERM_COLOR="never")

    def note(self, message):
        print(message, flush=True)
        with (self.log_dir / "summary.txt").open("a", encoding="utf-8") as f:
            f.write(message + "\n")

    def record(self, name, status, required, code=None, duration=None):
        row = dict(name=name, status=status, required=required, exit_code=code,
                   duration_s=None if duration is None else round(duration, 3))
        self.steps.append(row)
        self.note(f"{status} {name} exit={code if code is not None else 'unavailable'}"
                  f" duration_s={row['duration_s']} required={required}")
        with (self.log_dir / "results.jsonl").open("a", encoding="utf-8") as f:
            f.write(json.dumps(row, ensure_ascii=False) + "\n")

    def skip(self, name, reason, required=True):
        self.note(f"REASON {name}: {reason}")
        self.record(name, "SKIP", required)

    def stop_tree(self, p):
        """Best effort, scoped to the process launched for this step."""
        if p.poll() is not None:
            return
        try:
            if os.name == "nt":
                killer = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "taskkill.exe"
                with (self.log_dir / "process_cleanup.log").open("ab") as log:
                    subprocess.run([str(killer), "/PID", str(p.pid), "/T", "/F"],
                                   stdout=log, stderr=subprocess.STDOUT, timeout=10,
                                   check=False)
            else:
                os.killpg(p.pid, signal.SIGKILL)
        except (OSError, subprocess.SubprocessError) as exc:
            self.note(f"WARNING cleanup {p.pid}: {exc}")
        try:
            p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            try:
                p.kill()
                p.wait(timeout=5)
            except (OSError, subprocess.TimeoutExpired) as exc:
                self.note(f"WARNING could not confirm exit of PID {p.pid}: {exc}")

    def run(self, name, argv, cwd=None, required=True, timeout=None):
        cwd = Path(cwd or self.crate)
        timeout = self.test_timeout if timeout is None else timeout
        argv = [str(x) for x in argv]
        stdout = self.log_dir / f"{name}.stdout.log"
        stderr = self.log_dir / f"{name}.stderr.log"
        (self.log_dir / f"{name}.command.txt").write_text(
            json.dumps(dict(argv=argv, cwd=str(cwd), timeout_s=timeout,
                            required=required), ensure_ascii=False, indent=2),
            encoding="utf-8")
        self.active = name
        self.note(f"START {name} timeout_s={timeout} required={required}")
        start = time.monotonic()
        status, code, p = "FAIL", None, None
        try:
            opts = (dict(creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
                    if os.name == "nt" else dict(start_new_session=True))
            with stdout.open("wb") as out, stderr.open("wb") as err:
                p = subprocess.Popen(argv, cwd=cwd, env=self.env, stdout=out,
                                     stderr=err, stdin=subprocess.DEVNULL, **opts)
                heartbeat = start + 10
                while True:
                    remaining = timeout - (time.monotonic() - start)
                    try:
                        code = p.wait(timeout=max(0, min(1, remaining)))
                        status = "PASS" if code == 0 else ("FAIL" if required else "ADVISORY")
                        break
                    except subprocess.TimeoutExpired:
                        now = time.monotonic()
                        if now - start >= timeout:
                            status = "TIMEOUT"
                            self.stop_tree(p)
                            code = p.returncode
                            break
                        if now >= heartbeat:
                            self.note(f"RUNNING {name} elapsed_s={now-start:.1f}"
                                      f" stdout_bytes={stdout.stat().st_size} stderr_bytes={stderr.stat().st_size}")
                            heartbeat = now + 10
        except KeyboardInterrupt:
            status = "ABORTED"
            if p is not None:
                self.stop_tree(p)
                code = p.returncode
            raise
        except (OSError, ValueError) as exc:
            with stderr.open("ab") as f:
                f.write((str(exc) + "\n").encode("utf-8", errors="replace"))
            status = "FAIL" if required else "ADVISORY"
        finally:
            if p is not None and p.poll() is None:
                self.stop_tree(p)
            self.record(name, status, required, code, time.monotonic() - start)
            self.active = None
        if status != "PASS":
            for log in (stderr, stdout):
                if log.exists():
                    # Bound console output; raw logs in ZIP remain complete.
                    with log.open("rb") as f:
                        f.seek(max(0, log.stat().st_size - 12000))
                        tail = f.read().decode("utf-8", errors="replace").splitlines()[-12:]
                    for line in tail:
                        print(line, flush=True)
        return status == "PASS"

    def test_suites(self, cargo, prefix, release=False):
        common = list(cargo) + ["test", "--offline"] + (["--release"] if release else [])
        harness = ["--", "--nocapture", "--test-threads=1"]
        if not self.run(prefix + "-build", common + ["--all-targets", "--no-run"],
                        timeout=self.build_timeout):
            self.skip(prefix + "-run", "test executable build failed")
            return False
        ok = self.run(prefix + "-unit", common + ["--lib", "--bins"] + harness)
        suites = sorted((self.crate / "tests").glob("*.rs"))
        if not suites:
            self.skip(prefix + "-integration", "no integration targets found")
            ok = False
        for suite in suites:
            passed = self.run(prefix + "-" + suite.stem, common + ["--test", suite.stem] + harness)
            ok = ok and passed
        passed = self.run(prefix + "-doc", common + ["--doc"] + harness)
        return ok and passed

    def execute(self, args):
        rustc, cargo = shutil.which("rustc"), shutil.which("cargo")
        if rustc:
            self.run("01_rustc_version", [rustc, "-Vv"])
        else:
            self.skip("01_rustc_version", "rustc not found on PATH")
        if cargo:
            self.run("02_cargo_version", [cargo, "-V"])
            checked = self.run("03_cargo_check", [cargo, "check", "--offline", "--all-targets"],
                               timeout=self.build_timeout)
            if checked:
                self.test_suites([cargo], "04_debug")
                if args.full:
                    self.test_suites([cargo], "05_release", release=True)
                    for name, binary, size in [
                        ("06_bench_7000", "simulation_bench", "1000"),
                        ("07_bench_35000", "simulation_bench", "5000"),
                        ("08_scheduler_workers", "scheduler_bench", "20000"),
                    ]:
                        self.run(name, [cargo,"run","--offline","--release","--bin",binary,"--",size],
                                 timeout=self.build_timeout)
            else:
                self.skip("04_debug", "cargo check failed; fix compilation before testing")
                if args.full:
                    self.skip("05_release_and_benchmarks", "cargo check failed")
            if args.clippy:
                self.run("09_clippy", [cargo,"clippy","--offline","--all-targets"],
                         required=False, timeout=self.build_timeout)
            if args.format_check:
                self.run("10_fmt", [cargo,"fmt","--all","--","--check"],
                         required=False, timeout=self.build_timeout)
        else:
            self.skip("02_cargo_version", "cargo not found on PATH")
            self.skip("03_cargo_check", "cargo not found")
            self.skip("04_debug", "cargo not found")
            if args.full:
                self.skip("05_release_and_benchmarks", "cargo not found")
        if args.python_reference:
            py = [sys.executable]
            self.run("11_python_version", py + ["--version"], cwd=self.root, required=False)
            self.run("12_python_tests", py + ["-m","unittest","discover","-s","reference","-v"], cwd=self.root)
            for demo in ("ledger","materials","exchange","property","contracts","simulation","audit","save"):
                self.run("py_demo_" + demo, py + [f"reference/demo_{demo}.py"], cwd=self.root)

    def finish(self, completed):
        bad = sum(s["required"] and s["status"] != "PASS" for s in self.steps)
        skipped = sum(s["status"] == "SKIP" for s in self.steps)
        success = completed and bad == 0 and bool(self.steps)
        self.note(f"FINAL {'PASS' if success else 'FAIL'} steps={len(self.steps)}"
                  f" failed_or_required_skipped={bad} skipped={skipped} completed={completed}")
        self.note("Finished: " + dt.datetime.now().astimezone().isoformat())
        (self.log_dir / "results.json").write_text(
            json.dumps(dict(completed=completed, success=success, steps=self.steps),
                       ensure_ascii=False, indent=2), encoding="utf-8")
        archive = self.log_dir.parent / f"native-check-{self.log_dir.name}.zip"
        try:
            with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED) as z:
                for file in sorted(self.log_dir.iterdir()):
                    if file.is_file():
                        z.write(file, file.name)
            print(f"Send this archive: {archive}", flush=True)
        except (OSError, zipfile.BadZipFile) as exc:
            print(f"ZIP failed ({exc}); send folder: {self.log_dir}", flush=True)
            return 1
        return 0 if success else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--python-reference", action="store_true")
    parser.add_argument("--clippy", action="store_true")
    parser.add_argument("--format-check", action="store_true")
    parser.add_argument("--build-timeout-seconds", type=int, default=300)
    parser.add_argument("--test-timeout-seconds", type=int, default=120)
    args = parser.parse_args()
    if not all(10 <= t <= 3600 for t in (args.build_timeout_seconds, args.test_timeout_seconds)):
        parser.error("timeouts must be 10..3600 seconds")
    root = Path(__file__).resolve().parent
    if not (root / "rust" / "Cargo.toml").is_file():
        parser.error("rust/Cargo.toml missing; extract full project")
    stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    r = Runner(root, root / "native_check_logs" / stamp,
               args.build_timeout_seconds, args.test_timeout_seconds)
    r.note("Dark World Engine 2.0 v0.7.8 native acceptance runner r3 (Python subprocess)")
    r.note("Started: " + dt.datetime.now().astimezone().isoformat())
    r.note(f"Options: {vars(args)}")
    (r.log_dir / "environment.txt").write_text(
        f"Python: {sys.version}\nOS: {platform.platform()}\n"
        f"Logical processors: {os.cpu_count()}\nRUST_BACKTRACE: 1\n",
        encoding="utf-8")
    completed = False
    try:
        r.execute(args)
        completed = True
    except KeyboardInterrupt:
        r.note("INCOMPLETE: interrupted by user")
    except Exception as exc:
        r.note(f"RUNNER FAILURE: {type(exc).__name__}: {exc}")
    return r.finish(completed)


if __name__ == "__main__":
    sys.exit(main())
