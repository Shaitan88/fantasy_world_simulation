"""Non-invasive profiling of a supplied Python Dark World checkout."""
import argparse, cProfile, hashlib, json, os, platform, pstats, sys, tempfile
try:
    import resource
except ImportError:
    resource=None
from pathlib import Path
from time import perf_counter, process_time

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--legacy',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--width',type=int,required=True);p.add_argument('--height',type=int,required=True)
    p.add_argument('--kingdoms',type=int,required=True);p.add_argument('--months',type=int,default=12)
    p.add_argument('--seed',type=int,default=2026);p.add_argument('--profile-months',type=int,default=3)
    a=p.parse_args();sys.path.insert(0,str(a.legacy.resolve()))
    import darkworld
    from darkworld.generation import generate_world
    from darkworld.simulation import Simulation
    from darkworld.persistence import validate,save_world,load_world,to_dict
    from darkworld.economic_ledger import custody
    t=perf_counter();w=generate_world(a.seed,a.width,a.height,a.kingdoms);generation=perf_counter()-t
    opening=custody(w)['gold']
    s=Simulation(w);samples=[];cpu=process_time()
    for _ in range(a.months):
        t=perf_counter();s.tick();samples.append(perf_counter()-t)
    cpu=process_time()-cpu
    t=perf_counter();validate(w);validation=perf_counter()-t
    with tempfile.TemporaryDirectory() as d:
        path=Path(d)/'world.json';t=perf_counter();save_world(w,path);save_time=perf_counter()-t
        size=path.stat().st_size;sha=hashlib.sha256(path.read_bytes()).hexdigest()
        t=perf_counter();copy=load_world(path);load_time=perf_counter()-t
        assert to_dict(copy)==to_dict(w)
    result={'version':darkworld.__version__,'python':sys.version,'platform':platform.platform(),'cpus_affinity':len(os.sched_getaffinity(0)) if hasattr(os,'sched_getaffinity') else os.cpu_count(),
            'seed':a.seed,'width':a.width,'height':a.height,'kingdoms':a.kingdoms,'months':a.months,'generation_s':generation,
            'tick_samples_s':samples,'simulation_s':sum(samples),'cpu_s':cpu,'validation_s':validation,'save_s':save_time,'load_s':load_time,'save_bytes':size,
            'peak_rss_kib':resource.getrusage(resource.RUSAGE_SELF).ru_maxrss if resource is not None and sys.platform.startswith('linux') else None,'population':w.population,'characters':len(w.characters),'settlements':len(w.settlements),'events':len(w.events),'gold_opening':opening,'gold_closing':custody(w)['gold'],'roundtrip_equal':True,'sha256':sha}
    if a.profile_months:
        profiler=cProfile.Profile();profiler.enable();Simulation(copy).run(a.profile_months);profiler.disable()
        stats=pstats.Stats(profiler)
        rows=[]
        for (f,l,name),(cc,n,tt,ct,_) in stats.stats.items():
            if 'darkworld' in f:
                rows.append({'file':f.split('darkworld/')[-1],'line':l,'function':name,'calls':n,'self_s':tt,'cumulative_s':ct})
        result['profile']={'months':a.profile_months,'total_s':stats.total_tt,'calls':stats.total_calls,'top_self':sorted(rows,key=lambda r:-r['self_s'])[:25],'top_cumulative':sorted(rows,key=lambda r:-r['cumulative_s'])[:35]}
    a.output.parent.mkdir(exist_ok=True,parents=True);a.output.write_text(json.dumps(result,ensure_ascii=False,indent=2));print(a.output,round(result['simulation_s'],3),size,flush=True)
if __name__=='__main__':main()
