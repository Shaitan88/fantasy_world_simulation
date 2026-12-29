"""Synthetic reference only: subset join and owned projection; no native speed claim."""
import argparse
import json
import platform
from statistics import median
from time import perf_counter
from components import ComponentWorld, AccessPlan, ComponentId as C, Mutation, Vitality, Classification
from entities import Kind, UNKNOWN


def bench(n, repeats):
    w = ComponentWorld(1)
    t = perf_counter()
    ids = [w.spawn(Kind.CREATURE,'Creature',UNKNOWN) for _ in range(n)]
    spawn = perf_counter()-t
    p = AccessPlan([C.VITALITY,C.CLASSIFICATION],[C.VITALITY,C.CLASSIFICATION])
    mutations = [Mutation(i,C.VITALITY,Vitality(4,5)) for i in ids[::2]]
    mutations += [Mutation(i,C.CLASSIFICATION,Classification('beast:wolf')) for i in ids[::20]]
    s = w.snapshot(p)
    t = perf_counter()
    count = w.commit_components(s,mutations)
    commit = perf_counter()-t
    expected = tuple(ids[::20])
    scan_times, join_times = [], []
    for _ in range(repeats):
        t = perf_counter()
        full = w.snapshot(p)
        actual = tuple(r.id for r in full.rows if len(r.values)==2)
        scan_times.append(perf_counter()-t)
        t = perf_counter()
        joined = w.snapshot(p,required=[C.VITALITY,C.CLASSIFICATION])
        join_times.append(perf_counter()-t)
        assert tuple(r.id for r in joined.rows)==actual==expected
    w.validate()
    return dict(entities=n,mutations=count,matched=len(expected),spawn_s=spawn,commit_s=commit,
                full_projection_filter_median_s=median(scan_times),selective_projection_median_s=median(join_times),
                repeats=repeats, python=platform.python_version())


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--sizes',nargs='+',type=int,default=[10000,100000])
    parser.add_argument('--repeats',type=int,default=5)
    args=parser.parse_args()
    print(json.dumps([bench(n,args.repeats) for n in args.sizes],indent=2))
