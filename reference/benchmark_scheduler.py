"""CPU-bound synthetic shard workload; measure GIL thread reference, not Rust speed."""
import argparse
import hashlib
import json
from time import perf_counter
from components import ComponentWorld, ComponentId as C, AccessPlan, Mutation, Scope, Vitality
from entities import Kind, UNKNOWN
from scheduler import Scheduler, Task
from kernel import draw
from simtime import Instant

P = AccessPlan([C.VITALITY],[C.VITALITY])
RO = AccessPlan([C.VITALITY])


def work(s):
    out=[]
    for r in s.rows:
        x = s.get(r.id,C.VITALITY).current
        for seq in range(8):
            x = draw(2026,s.at.seconds,r.id,x,seq)%10000
        out.append(Mutation(r.id,C.VITALITY,Vitality(x,10000)))
    return out


def audit(s):
    assert all(0<=s.get(r.id,C.VITALITY).current<=10000 for r in s.rows)
    return ()


def run(n,workers,shards,steps):
    w=ComponentWorld(1)
    ids=[w.spawn(Kind.CHARACTER,'Subject',UNKNOWN) for _ in range(n)]
    w.commit_components(w.snapshot(P),[Mutation(i,C.VITALITY,Vitality(0,10000)) for i in ids])
    scopes=[Scope(ids[k::shards]) for k in range(shards)]
    tasks=[Task(k+1,P,work,scope) for k,scope in enumerate(scopes)]
    tasks += [Task(shards+k+1,P,work,scope,after=(k+1,)) for k,scope in enumerate(scopes)]
    tasks += [Task(2*shards+1,RO,audit,after=tuple(range(shards+1,2*shards+1)))]
    if workers%2==0:tasks.reverse()
    reports=[]
    with Scheduler(workers) as scheduler:
        t=perf_counter()
        for step in range(steps):
            w.advance_time(Instant(step+1))
            report=scheduler.run(w,tasks)
            reports.append([(r.tasks,r.changes,r.revision_after-r.revision_before) for r in report])
        elapsed=perf_counter()-t
    s=w.snapshot(RO)
    digest=hashlib.sha256(''.join(f'{r.id}:{s.get(r.id,C.VITALITY).current}\n' for r in s.rows).encode()).hexdigest()
    w.validate()
    return dict(workers=workers,entities=n,shards=shards,steps=steps,elapsed_s=elapsed,digest=digest,
                revision=w.revision,waves_per_step=len(reports[0]),effective_mutations=sum(x[1] for step in reports for x in step),
                trace_hash=hashlib.sha256(repr(reports).encode()).hexdigest())


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--size',type=int,default=20000)
    p.add_argument('--shards',type=int,default=16)
    p.add_argument('--steps',type=int,default=2)
    a=p.parse_args()
    assert a.size>=a.shards>0 and a.steps>0
    results=[run(a.size,w,a.shards,a.steps) for w in (1,2,4,8)]
    assert len({(r['digest'],r['trace_hash'],r['revision'],r['effective_mutations']) for r in results})==1
    print(json.dumps(dict(runs=results,identical=True),indent=2))
