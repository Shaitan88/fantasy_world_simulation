import json,statistics,time
from kernel import Buyer,Offer,prices,clear
from pathlib import Path
if __name__=='__main__':
    rows=[]
    for n in (1000,10000,100000):
        buyers=[Buyer(i,100+i%500) for i in range(1,n+1)]
        reference=prices(buyers,42,12,1)
        for workers in (1,2,4):
            ts=[];cs=[]
            for _ in range(3):
                t=time.perf_counter();a=prices(buyers,42,12,workers);ts.append(time.perf_counter()-t)
                assert a==reference
                t=time.perf_counter();out=clear(buyers,Offer(0,n*2,7),a);cs.append(time.perf_counter()-t)
            rows.append(dict(buyers=n,workers=workers,plan_median_s=statistics.median(ts),commit_median_s=statistics.median(cs),deals=len(out[3]),remaining=out[1],seller_cash=out[2],equal=True))
    Path('../benchmarks/reference_benchmark.json').write_text(json.dumps(rows,indent=2))
    print(json.dumps(rows,indent=2))
