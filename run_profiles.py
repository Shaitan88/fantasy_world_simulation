"""Reproducible opt-in release profiles; uses the acceptance runner's bounded subprocesses."""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import sys
from collections import defaultdict
from run_native_checks import Runner


def parse_metrics(text, kind, profiled):
    """Parse only benchmark's explicit machine-readable lines (not Cargo timing)."""
    rows = []
    for line in text.splitlines():
        if line.startswith(("workers=", "cycles=")):
            fields = dict(part.split("=", 1) for part in line.split())
            rows.append(dict(fields=fields, phases={}, counters={}))
        elif line.startswith(("PROFILE ", "PROFILE_COUNTERS ")):
            if not rows:
                raise ValueError("profile before benchmark row")
            tag, *items = line.split()
            fields = dict(part.split("=", 1) for part in items)
            if tag == "PROFILE":
                phase = fields.pop("phase")
                if phase in rows[-1]["phases"]:
                    raise ValueError("duplicate phase")
                rows[-1]["phases"][phase] = {k:int(v) for k,v in fields.items()}
            else:
                rows[-1]["counters"] = {k:int(v) for k,v in fields.items()}
    if not rows or any(bool(r["phases"]) != profiled or bool(r["counters"]) != profiled for r in rows):
        raise ValueError("missing or unexpected profile")
    for row in rows:
        f = row["fields"]
        if kind == "scheduler":
            row["key"] = [kind,int(f["entities"]),int(f["draws"]),int(f["workers"]),profiled]
            row["elapsed_ms"] = float(f["elapsed_ms"])
        else:
            row["key"] = [kind,int(f["cycles"]),profiled]
            row["elapsed_ms"] = 1000*float(f["commit_s"])
            row["commits_per_s"] = float(f["commits_per_s"])
    return rows


def summarize(rows):
    groups = defaultdict(list)
    for r in rows:
        groups[tuple(r["key"])].append(r)
    result = []
    for key, samples in sorted(groups.items()):
        observed = [s["elapsed_ms"] for s in samples]
        result.append(dict(key=list(key),samples=len(samples),median_ms=statistics.median(observed),
                           min_ms=min(observed),max_ms=max(observed),
                           median_commits_per_s=statistics.median([s["commits_per_s"] for s in samples])
                           if "commits_per_s" in samples[0] else None))
    baseline = {tuple(r["key"]):r["median_ms"] for r in result}
    for r in result:
        key = r["key"]
        if key[0]=="scheduler" and key[-1] is False and r["median_ms"]>0:
            one = baseline.get((key[0],key[1],key[2],1,False))
            if one is not None: r["speedup_vs_one"] = one / r["median_ms"]
    return result


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--quick",action="store_true",help="256 entities; 100 economic cycles; 2 repetitions")
    p.add_argument("--repeats",type=int)
    p.add_argument("--workers",help="comma-separated counts (1 always included)")
    p.add_argument("--timeout",type=int,default=300)
    args=p.parse_args()
    repeats=args.repeats if args.repeats is not None else (2 if args.quick else 5)
    cpu=os.cpu_count() or 1
    try:
        workers=sorted(set([1]+([int(w) for w in args.workers.split(",")] if args.workers else
                                 [w for w in (1,2,4,8,12) if w<=cpu])))
    except ValueError:
        p.error("invalid worker count")
    if not 1<=repeats<=20 or not all(1<=w<=64 for w in workers) or not 10<=args.timeout<=3600:
        p.error("repeats 1..20, workers 1..64, timeout 10..3600")
    root=Path(__file__).resolve().parent
    stamp=dt.datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    r=Runner(root,root/"profile_runs"/stamp,args.timeout,args.timeout)
    r.note("DWE2 v0.7.1 release profiling; diagnostic clocks only when --profile")
    r.note(f"OS={platform.platform()} CPU={platform.processor()} logical={cpu} workers={workers} seed=2026 repeats={repeats}")
    cargo=shutil.which("cargo")
    rows=[]
    completed=False
    try:
        if not cargo:
            r.skip("cargo", "cargo missing on PATH")
        else:
            r.run("cargo_version",[cargo,"-V"])
            if shutil.which("rustc"):r.run("rustc_version",["rustc","-Vv"])
            if r.run("build",[cargo,"build","--offline","--release","--bin","scheduler_bench","--bin","simulation_bench"]):
                workloads=[("scheduler",["256","--draws=8"])] if args.quick else [
                    ("scheduler",[str(n),f"--draws={d}"]) for n in (20000,100000) for d in (8,64)]
                workloads += [("simulation",[str(n)]) for n in ((100,) if args.quick else (1000,5000))]
                for idx,(kind,params) in enumerate(workloads):
                    binary=kind+"_bench"
                    base=[cargo,"run","--offline","--release","--bin",binary,"--"]+params
                    if kind=="scheduler":base+=["--workers="+",".join(map(str,workers))]
                    # Warm-up is logged but not included in statistics.
                    if not r.run(f"w{idx}_warmup",base):continue
                    for k in range(repeats):
                        for mode in (False,True):
                            name=f"w{idx}_r{k}_"+("profile" if mode else "plain")
                            if r.run(name,base+(["--profile"] if mode else [])):
                                try:
                                    parsed=parse_metrics((r.log_dir/(name+".stdout.log")).read_text(encoding="utf-8"),kind,mode)
                                    if kind=="scheduler" and [v["key"][3] for v in parsed]!=workers:
                                        raise ValueError("worker count mismatch")
                                    rows.extend(parsed)
                                except (KeyError,ValueError) as exc:
                                    r.note(f"METRICS ERROR {name}: {exc}")
                                    r.record(name+"_parse","FAIL",True)
                completed=True
    except KeyboardInterrupt:
        r.note("INCOMPLETE: interrupted")
    except Exception as exc:
        r.note(f"PROFILE FAILURE: {type(exc).__name__}: {exc}")
    (r.log_dir/"metrics.json").write_text(json.dumps(rows,indent=2),encoding="utf-8")
    (r.log_dir/"medians.json").write_text(json.dumps(summarize(rows),indent=2),encoding="utf-8")
    return r.finish(completed)


if __name__=="__main__":
    sys.exit(main())
