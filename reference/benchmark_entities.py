"""Identical logical workload for Python reference and native candidate.
All times exclude correctness checks unless labeled validation.
"""
import json,time,platform,sys
from pathlib import Path
from entities import *
def elapsed(t):return time.perf_counter()-t
def run(n,places=1000,queries=100):
    w=World(101);t=time.perf_counter();provinces=[];settlements=[]
    for i in range(places):
        p=w.spawn(Kind.PROVINCE,'Province',ANCHOR);provinces.append(p)
        for j in range(2):settlements.append(w.spawn(Kind.SETTLEMENT,'Settlement',at(p)))
    people=[w.spawn(Kind.CHARACTER,'Subject',at(settlements[i%len(settlements)])) for i in range(n)]
    spawn=elapsed(t);t=time.perf_counter()
    for i in range(0,n,5):w.relocate(people[i],at(settlements[(i+1)%len(settlements)]))
    move=elapsed(t);t=time.perf_counter()
    for i in range(0,n,10):
        w.retire(people[i],1,'benchmark recycle')
        people[i]=w.spawn(Kind.CHARACTER,'Subject',at(settlements[(i+7)%len(settlements)]),1)
    churn=elapsed(t)
    keys=[settlements[(i*19)%len(settlements)] for i in range(queries)]
    t=time.perf_counter();indexed=[w.residents(key) for key in keys];idx=elapsed(t)
    # A pure full scan of same hot component data, not historic records.
    snapshot=[(w.resolve(h),p) for h,p in zip(w._column.handles,w._column.values)]
    t=time.perf_counter();scanned=[tuple(sorted(i for i,p in snapshot if p.mode=='at' and p.target==key)) for key in keys];scan=elapsed(t)
    assert indexed==scanned
    t=time.perf_counter();w.validate();validation=elapsed(t)
    return dict(subjects=n,provinces=places,settlements=len(settlements),queries=queries,
                active=len(w._column.values),records=len(w._records),slots=len(w._slots),relocations=(n+4)//5,recycles=(n+9)//10,
                spawn_s=spawn,move_s=move,churn_s=churn,indexed_s=idx,scan_s=scan,validate_s=validation,
                exact=True,query_hits=sum(map(len,indexed)),revision=w.revision)
if __name__=='__main__':
    data={'engine':'Python reference only','python':sys.version,'platform':platform.platform(),'runs':[run(n) for n in (1000,10000,100000)]}
    out=Path(__file__).resolve().parents[1]/'benchmarks'/'entity_reference.json';out.write_text(json.dumps(data,indent=2));print(json.dumps(data,indent=2))
