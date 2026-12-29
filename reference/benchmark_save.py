"""Measure reference snapshot encode/decode on an actual synthetic owner workload."""
import argparse,time,json,hashlib
from benchmark_simulation import run
from save import encode,decode

def main(cycles):
    def measure(sim):
        start=time.perf_counter();data=encode(sim);encoded=time.perf_counter()-start
        start=time.perf_counter();restored=decode(data,sim.world.key);decoded=time.perf_counter()-start
        assert encode(restored)==data
        print(json.dumps(dict(cycles=cycles,commits=len(sim.journal()),bytes=len(data),encode_s=encoded,decode_s=decoded,sha256=hashlib.sha256(data).hexdigest(),identical=True),sort_keys=True))
    run(cycles,checkpoint_hook=measure)
if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--cycles',type=int,default=1000);args=parser.parse_args()
    if not 1<=args.cycles<=10000:parser.error('cycles must be 1..10000')
    main(args.cycles)
