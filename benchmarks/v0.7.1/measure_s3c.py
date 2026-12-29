"""Pair full/hot opens of the same WAL in fresh Windows processes."""
import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile


class ProcessMemory(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        *((field, ctypes.c_size_t) for field in (
            "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage",
            "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage",
            "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage",
        )),
    ]


def counters(pid):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    psapi.GetProcessMemoryInfo.argtypes = [
        wintypes.HANDLE, ctypes.POINTER(ProcessMemory), wintypes.DWORD,
    ]
    handle = kernel.OpenProcess(0x410, False, pid)  # QueryInformation | VMRead
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        memory = ProcessMemory()
        memory.cb = ctypes.sizeof(memory)
        if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.cb):
            raise ctypes.WinError(ctypes.get_last_error())
        return memory.PeakWorkingSetSize, memory.WorkingSetSize
    finally:
        kernel.CloseHandle(handle)


def measure(exe, db, mode):
    with subprocess.Popen([exe, "measure", db], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as worker:
        sample = worker.stdout.readline().strip()
        us, hot, cut, skipped, skipped_bytes, rows = sample.split(",")
        assert hot == str(mode == "hot").lower()
        peak_bytes, resident_bytes = counters(worker.pid)
        worker.communicate("\n", timeout=10)
        assert worker.returncode == 0
    return dict(open_us=int(us), cut=int(cut), skipped_frames=int(skipped),
                skipped_frame_bytes=int(skipped_bytes), live_sim_journal_rows=int(rows),
                peak_working_set_bytes=peak_bytes, working_set_bytes=resident_bytes)


def summarize(samples, key):
    values = sorted(sample[key] for sample in samples)
    return dict(min=values[0], median=statistics.median(values), max=values[-1],
                p95=values[(95 * len(values) + 99) // 100 - 1])


def experiment(exe, db, covered, count):
    subprocess.run([exe, "build", db, str(covered)], check=True)
    hot = db / f"hot-{covered + 2:020}.ref"
    hidden = hot.with_suffix(".hidden")
    full = db / f"checkpoint-{covered + 2:020}.snap"
    samples = {"full": [], "hot": []}
    sizes = dict(full_state_bytes=full.stat().st_size,
                 hot_state_bytes=hot.with_suffix(".state").stat().st_size,
                 hot_index_bytes=hot.with_suffix(".index").stat().st_size,
                 hot_ref_bytes=hot.stat().st_size)
    for turn in range(count + 1):
        for mode in (("full", "hot") if turn % 2 == 0 else ("hot", "full")):
            if mode == "full" and hot.exists():
                hot.rename(hidden)
            if mode == "hot" and hidden.exists():
                hidden.rename(hot)
            row = measure(exe, db, mode)
            if turn:
                samples[mode].append(row)
    keys = ("open_us", "peak_working_set_bytes", "working_set_bytes")
    return dict(covered_frames=covered, suffix_frames=32, sizes=sizes, samples=samples,
                stats={mode: {key: summarize(rows, key) for key in keys}
                       for mode, rows in samples.items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--samples", type=int, default=9)
    parser.add_argument("--covered", type=int, nargs="+", default=[512, 4096])
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="s3c-") as temp:
        results = [experiment(args.exe.resolve(), Path(temp) / str(n), n, args.samples)
                   for n in args.covered]
    report = dict(platform=platform.platform(), cpu=platform.processor(),
                  rustc=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  workers=1, rng_seed=None, warmup_per_mode=1,
                  workload="one secured loan with title transfer and deadline, then idle commits",
                  cache="ordinary Windows file cache, paired alternating fresh processes",
                  scenarios=results)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps([{key: row[key] for key in ("covered_frames", "sizes", "stats")}
                      for row in results], indent=2))


if __name__ == "__main__":
    main()
