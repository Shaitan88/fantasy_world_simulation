"""Dense pending-queue benchmark, including invalidation churn."""
import argparse
import json
from time import perf_counter
from agenda import Agenda, EventKey, EventKind, EventSpec, Schedule, Cancel, Reschedule, Disposition
from simtime import Instant


def run(n):
    a=Agenda()
    def key(i):return EventKey(11,i)
    t=perf_counter()
    a.edit([Schedule(EventSpec(key(i),Instant((i*7919)%1000003+1),1,EventKind.SIGNAL))
            for i in range(n,0,-1)])
    insert=perf_counter()-t
    t=perf_counter()
    changes=[Cancel(key(i)) for i in range(10,n+1,10)]
    changes += [Reschedule(key(i),Instant(2000000+i),2) for i in range(5,n+1,10)]
    changed=a.edit(changes)
    edit=perf_counter()-t
    expected=sorted(((2000000+i,2,i) if i%10==5 else ((i*7919)%1000003+1,1,i))
                    for i in range(1,n+1) if i%10!=0)
    actual=[]
    def handler(e):
        actual.append((e.spec.at.seconds,e.spec.phase,e.spec.key.serial))
        return Disposition.CONTINUE,()
    t=perf_counter()
    result=a.run_until(Instant(2000000+n),n,handler)
    execution=perf_counter()-t
    assert actual==expected and result.reached_target and a.pending_count()==0
    a.validate()
    return dict(initial_pending=n,edits=changed,processed=result.processed,insert_s=insert,edit_s=edit,execute_s=execution,matching_order=True)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--size',type=int,default=100000)
    args=p.parse_args()
    print(json.dumps(run(args.size),indent=2))
