"""Synthetic 500-year multiscale agenda workload; not a simulation of gameplay."""
import argparse
from collections import Counter
import hashlib
import json
from time import perf_counter
from agenda import Agenda, EventKey, EventKind, EventSpec, Schedule, Cancel, Reschedule, Repeat, Disposition
from simtime import Calendar, Date, Month, Leap, Instant, Span, DAY


def run(years, chunk, reverse):
    cal = Calendar([Month(f'M{i+1}',days) for i,days in enumerate([31,28,31,30,31,30,31,31,30,31,30,31])],Leap(4,2,1))
    until = cal.to_instant(Date(years+1,1,1))
    a = Agenda()
    e = EventKind
    def add(source,serial,at,phase,kind,repeat=None):
        return Schedule(EventSpec(EventKey(source,serial),at,phase,kind,repeat=repeat))
    initial = [
        add(1,1,Instant(DAY),10,e.ECONOMIC_CYCLE,Repeat(Span.days(1))),
        add(2,1,cal.to_instant(Date(1,2,1)),10,e.ECONOMIC_CYCLE),
        add(3,1,cal.to_instant(Date(2,1,1)),5,e.CLIMATE_CYCLE),
        add(4,1,Instant(900),20,e.BATTLE_ROUND,Repeat(Span(10),119)),
        add(5,1,Instant(8*DAY),10,e.JOURNEY_ARRIVAL),
        add(5,2,Instant(9*DAY),10,e.JOURNEY_ARRIVAL),
        add(6,1,Instant(2*DAY),1,e.SIGNAL),
    ]
    a.edit(reversed(initial) if reverse else initial)
    counts = Counter()
    digest = hashlib.sha256()
    highlights = []
    def handler(event):
        s = event.spec
        k = s.key
        counts[k.source] += 1
        digest.update(f'{s.at.seconds}:{s.phase}:{k.source}:{k.serial}:{event.occurrence}:{int(s.kind)}\n'.encode())
        edits = []
        if k.source == 2:
            date = cal.from_instant(s.at)
            nxt = cal.add_months(date,1,1)
            edits = [add(2,k.serial+1,cal.to_instant(nxt),10,e.ECONOMIC_CYCLE),
                     add(7,k.serial,s.at,11,e.SIGNAL)]
        elif k.source == 3:
            date = cal.from_instant(s.at)
            edits = [add(3,k.serial+1,cal.to_instant(Date(date.year+1,1,1)),5,e.CLIMATE_CYCLE)]
        elif k.source == 6:
            edits = [Reschedule(EventKey(5,1),Instant(10*DAY),10),Cancel(EventKey(5,2))]
            highlights.append({'second':s.at.seconds,'action':'reschedule one journey, cancel another'})
        elif k.source == 5:
            highlights.append({'second':s.at.seconds,'action':'journey arrival'})
        elif k.source == 4 and event.occurrence in (0,119):
            highlights.append({'second':s.at.seconds,'action':f'battle round {event.occurrence+1}'})
        return Disposition.CONTINUE,edits
    t = perf_counter()
    calls = 0
    peak_pending_between_calls = a.pending_count()
    while True:
        progress=a.run_until(until,chunk,handler)
        calls += 1
        peak_pending_between_calls=max(peak_pending_between_calls,a.pending_count())
        if progress.reached_target:
            break
    seconds=perf_counter()-t
    a.validate()
    days = until.seconds//DAY
    assert counts=={1:days,2:years*12,3:years,4:120,5:1,6:1,7:years*12}
    assert a.now==until and a.pending_count()==3
    return {'years':years,'days':days,'elapsed_simulated_seconds':until.seconds,'processed':sum(counts.values()),
            'event_counts':dict(sorted(counts.items())),'pending':a.pending_count(),'used_keys':a.used_count(),
            'wall_s':seconds,'digest':digest.hexdigest(),'chunk':chunk,'driver_calls':calls,
            'peak_pending_at_driver_boundaries':peak_pending_between_calls,'highlights':highlights}


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--years',type=int,default=500)
    args=p.parse_args()
    if args.years < 1:
        p.error('years must be positive')
    first=run(args.years,1000000000,False)
    second=run(args.years,997,True)
    assert first['digest']==second['digest']
    print(json.dumps({'uninterrupted':first,'chunked_reversed_input':second,'identical_traces':True},indent=2))
